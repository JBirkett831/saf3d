use super::*;
use crate::scene::{ObjectKind, Quality, Shape};
use crate::trace::Frame;
use crate::view::Quick;
use glam::Vec3;

const WIN: (f32, f32) = (800.0, 600.0);

fn ed() -> (Editor, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let mut e = Editor::new(Store::new(dir.path().to_path_buf()));
    e.on(Input::Resize(WIN), None);
    (e, dir)
}

/// An editor with `new_scene()` open, looking a little down at the sphere from +z.
fn open() -> (Editor, tempfile::TempDir) {
    let (mut e, d) = ed();
    e.new_scene_here();
    e.view = View {
        target: Vec3::new(0.0, 1.0, 0.0),
        yaw: 0.0,
        pitch: -15.0,
        dist: 8.0,
        fov: 50.0,
        through: None,
    };
    (e, d)
}

fn scene(e: &Editor) -> &Scene {
    e.scene.as_ref().unwrap()
}

fn id_of(e: &Editor, s: Shape) -> u64 {
    scene(e)
        .objects
        .iter()
        .find(|o| o.kind == ObjectKind::Shape(s))
        .unwrap()
        .id
}

fn sphere(e: &Editor) -> u64 {
    id_of(e, Shape::Sphere)
}

fn ground(e: &Editor) -> u64 {
    id_of(e, Shape::Ground)
}

fn obj(e: &Editor, id: u64) -> &crate::scene::Object {
    scene(e).get(id).unwrap()
}

fn scr(e: &Editor, p: Vec3) -> (f32, f32) {
    e.view.to_screen(p, WIN).unwrap()
}

fn mods(ctrl: bool, shift: bool) -> Mods {
    Mods {
        ctrl,
        shift,
        alt: false,
    }
}

fn key(c: char, ctrl: bool, shift: bool) -> Input {
    Input::Key {
        key: Key::Char(c),
        mods: mods(ctrl, shift),
        down: true,
    }
}

fn plain(k: Key) -> Input {
    Input::Key {
        key: k,
        mods: Mods::default(),
        down: true,
    }
}

fn esc() -> Input {
    plain(Key::Escape)
}

fn down(at: (f32, f32)) -> Input {
    Input::Down {
        at,
        button: Button::Primary,
        mods: Mods::default(),
    }
}

fn right_down(at: (f32, f32)) -> Input {
    Input::Down {
        at,
        button: Button::Secondary,
        mods: Mods::default(),
    }
}

fn up(e: &mut Editor, at: (f32, f32)) -> Vec<Effect> {
    e.on(
        Input::Up {
            at,
            button: Button::Primary,
        },
        None,
    )
}

fn click(e: &mut Editor, t: Target) -> Vec<Effect> {
    let mut fx = e.on(down((0.0, 0.0)), Some(t));
    fx.extend(up(e, (0.0, 0.0)));
    fx
}

fn press(e: &mut Editor, c: Control) -> Vec<Effect> {
    click(e, Target::Control(c))
}

fn type_in(e: &mut Editor, c: Control, text: &str) -> Vec<Effect> {
    press(e, c);
    assert_eq!(
        e.entering.as_ref().map(|x| x.0),
        Some(c),
        "click starts typing"
    );
    e.on(Input::Text(text.into()), None);
    e.on(plain(Key::Enter), None)
}

fn frame(done: bool) -> Frame {
    Frame {
        w: 4,
        h: 4,
        rgba: vec![9; 64],
        pass: 1,
        passes: 4,
        progress: if done { 1.0 } else { 0.25 },
        done,
    }
}

// ---- Ported from Safyre Image ------------------------------------------------

#[test]
fn shortcut_table() {
    let k = Key::Char;
    let m = mods;
    let cases = [
        (k('v'), m(false, false), Command::Tool(Tool::Select)),
        (k('r'), m(false, false), Command::Tool(Tool::Turn)),
        (k('s'), m(false, false), Command::Tool(Tool::Size)),
        (k('a'), m(false, false), Command::Tool(Tool::Add)),
        (k('c'), m(false, false), Command::Tool(Tool::Camera)),
        (k('k'), m(false, false), Command::Tool(Tool::Sky)),
        (Key::Delete, m(false, false), Command::Delete),
        (Key::Backspace, m(false, false), Command::Delete),
        (k('d'), m(true, false), Command::Duplicate),
        (k('z'), m(true, false), Command::Undo),
        (k('z'), m(true, true), Command::Redo),
        (k('y'), m(true, false), Command::Redo),
        (k('r'), m(true, false), Command::Render),
        (k('f'), m(false, false), Command::Frame),
        (Key::Escape, m(false, false), Command::Escape),
        (k('g'), m(true, false), Command::Group),
        (k('g'), m(true, true), Command::Ungroup),
    ];
    for (key, mods, want) in cases {
        assert_eq!(shortcut(&key, mods), Some(want), "{key:?} {mods:?}");
    }
    assert_eq!(shortcut(&k('q'), m(false, false)), None);
    assert_eq!(shortcut(&k('x'), m(true, false)), None);
    // Every tool's shortcut is its listed letter.
    for t in Tool::ALL {
        assert_eq!(
            shortcut(&k(t.key()), m(false, false)),
            Some(Command::Tool(t))
        );
    }
}

#[test]
fn copy_in_order() {
    let tools: Vec<_> = Tool::ALL.iter().map(|t| (t.name(), t.key())).collect();
    assert_eq!(
        tools,
        [
            ("Select", 'v'),
            ("Turn", 'r'),
            ("Size", 's'),
            ("Add", 'a'),
            ("Terrain", 't'),
            ("Camera", 'c'),
            ("Sky", 'k')
        ]
    );
    let scene: Vec<_> = SceneAction::MENU.iter().map(|a| a.label()).collect();
    assert_eq!(
        scene,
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
    let add: Vec<_> = AddItem::MENU.iter().map(|a| a.label()).collect();
    assert_eq!(
        add,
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
    let menu: Vec<_> = ObjectAction::MENU.iter().map(|a| a.label(true)).collect();
    assert_eq!(
        menu,
        [
            "Duplicate",
            "Group",
            "Ungroup",
            "Replicate…",
            "Randomize…",
            "Rename",
            "Hide",
            "Edit material",
            "Export…",
            "Delete"
        ]
    );
    assert_eq!(ObjectAction::Hide.label(false), "Show");
    assert_eq!(
        AddItem::MENU[4],
        AddItem::Shape(Shape::Torus { minor: 0.3 })
    );
}

#[test]
fn gallery_lists_recent_scenes() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().to_path_buf());
    for _ in 0..2 {
        let id = store.create();
        store.save(&id, &crate::scene::new_scene(), None).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let mut e = Editor::new(Store::new(dir.path().to_path_buf()));
    assert!(e.scene.is_none());
    assert_eq!(e.recent.len(), 2);
    // Forget takes it off the list and out of the store.
    click(&mut e, Target::Forget(0));
    assert_eq!(e.recent.len(), 1);
    assert_eq!(store.recent().len(), 1);
    click(&mut e, Target::Recent(0));
    assert!(e.scene.is_some());
}

#[test]
fn a_kept_scene_opens_in_one_drop_only() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().to_path_buf());
    let id = store.create();
    store.save(&id, &crate::scene::new_scene(), None).unwrap();
    let mut a = Editor::new(Store::new(dir.path().to_path_buf()));
    let mut b = Editor::new(Store::new(dir.path().to_path_buf()));
    assert!(a.open_kept(id.clone()).is_ok());
    let err = b.open_kept(id.clone()).unwrap_err();
    assert!(err.to_string().contains("another drop"), "{err}");
    assert!(b.scene.is_none());
    drop(a);
    assert!(b.open_kept(id).is_ok());
}

#[test]
fn a_newer_scene_is_never_opened() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().to_path_buf());
    let id = store.create();
    store.save(&id, &crate::scene::new_scene(), None).unwrap();
    let file = dir.path().join("scenes").join(&id.0).join("scene.json");
    let newer = std::fs::read_to_string(&file)
        .unwrap()
        .replace("\"version\": 6", "\"version\": 7");
    std::fs::write(&file, &newer).unwrap();
    let mut e = Editor::new(Store::new(dir.path().to_path_buf()));
    assert!(e.recent.is_empty(), "the gallery skips it");
    assert!(e.open_kept(id).is_err());
    assert!(e.scene.is_none());
    assert!(e.due_save(true).is_none());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), newer);
}

#[test]
fn back_to_gallery_keeps_the_scene_and_shows_it() {
    let (mut e, _d) = open();
    e.scene.as_mut().unwrap().name = "Beach".into();
    let fx = click(&mut e, Target::SceneMenu(SceneAction::Gallery));
    assert_eq!(fx, vec![Effect::ToGallery]);
    // What the app does: keep it, then close.
    let job = e.due_save(true).unwrap();
    e.store.save(&job.id, &job.scene, None).unwrap();
    e.close_scene();
    assert!(e.scene.is_none());
    assert_eq!(e.recent.len(), 1);
    assert_eq!(e.recent[0].name, "Beach");
    // Its claim was let go: it opens again here.
    let id = e.recent[0].id.clone();
    e.open_kept(id).unwrap();
    assert_eq!(scene(&e).name, "Beach");
}

#[test]
fn due_save_waits_for_quiet() {
    let (mut e, _d) = open();
    assert!(e.due_save(false).is_none(), "not 2 s yet");
    // Mid-drag, never.
    let s = scr(&e, Vec3::new(0.0, 1.0, 0.0));
    e.on(down(s), None);
    e.on(
        Input::Move {
            at: (s.0 + 30.0, s.1),
        },
        None,
    );
    e.changed_at = Some(Instant::now() - SAVE_AFTER * 2);
    assert!(e.due_save(false).is_none());
    up(&mut e, (s.0 + 30.0, s.1));
    e.changed_at = Some(Instant::now() - SAVE_AFTER * 2);
    let job = e.due_save(false).unwrap();
    assert_eq!(&job.scene, scene(&e));
    assert!(e.due_save(true).is_none(), "nothing new to keep");
}

#[test]
fn finished_render_becomes_the_thumb() {
    let (mut e, _d) = open();
    e.due_save(true);
    e.on(key('r', true, false), None);
    let g = e.render.generation;
    assert!(e.accept_frame(g, frame(false)));
    assert!(e.due_save(true).is_none(), "a part frame is no thumb");
    assert!(e.accept_frame(g, frame(true)));
    let job = e.due_save(true).unwrap();
    assert_eq!(job.thumb, Some(frame(true)));
    assert!(e.due_save(true).is_none(), "sent once");
}

#[test]
fn undo_mid_drag_does_not_panic() {
    let (mut e, _d) = open();
    let s = scr(&e, Vec3::new(0.0, 1.0, 0.0));
    e.on(down(s), None);
    e.on(key('z', true, false), None);
    e.on(key('z', true, false), None);
    e.on(
        Input::Move {
            at: (s.0 + 20.0, s.1),
        },
        None,
    );
    up(&mut e, (s.0 + 20.0, s.1));
}

#[test]
fn closing_mid_drag_ends_the_drag() {
    let (mut e, _d) = open();
    let s = scr(&e, Vec3::new(0.0, 1.0, 0.0));
    e.on(down(s), None);
    assert!(e.busy());
    e.close_scene();
    e.new_scene_here();
    e.on(
        Input::Move {
            at: (s.0 + 30.0, s.1),
        },
        None,
    );
    up(&mut e, (s.0 + 30.0, s.1));
    assert!(!e.busy());
}

#[test]
fn clicking_an_object_bead_again_closes_its_menu() {
    let (mut e, _d) = open();
    let id = sphere(&e);
    e.on(right_down((0.0, 0.0)), Some(Target::Object(id)));
    assert_eq!(e.menu, Some(Target::Object(id)));
    e.on(right_down((0.0, 0.0)), Some(Target::Object(id)));
    assert_eq!(e.menu, None);
    // A plain click selects.
    click(&mut e, Target::Object(id));
    assert_eq!(e.selected, Some(id));
}

#[test]
fn escape_closes_the_wheel_then_puts_the_tool_down() {
    let (mut e, _d) = open();
    e.selected = Some(sphere(&e));
    press(&mut e, Control::Colour(ColourFor::Surface));
    assert_eq!(e.picker, Some(ColourFor::Surface));
    e.on(esc(), None);
    assert!(e.picker.is_none(), "first closes the wheel");
    assert_eq!(e.tool, Some(Tool::Select));
    e.on(esc(), None);
    assert_eq!(e.tool, None, "then the tool goes");
    // With no tool, dragging on the view only orbits.
    let before = scene(&e).clone();
    let s = scr(&e, Vec3::new(0.0, 1.0, 0.0));
    e.on(down(s), None);
    e.on(
        Input::Move {
            at: (s.0 + 40.0, s.1),
        },
        None,
    );
    up(&mut e, (s.0 + 40.0, s.1));
    assert_eq!(scene(&e), &before);
    assert_ne!(e.view.yaw, 0.0);
}

#[test]
fn colour_wheel_sets_hue_saturation_and_brightness() {
    let (mut e, _d) = open();
    let id = sphere(&e);
    e.selected = Some(id);
    // Start from black.
    e.scene
        .as_mut()
        .unwrap()
        .get_mut(id)
        .unwrap()
        .material
        .colour = [0.0; 3];
    press(&mut e, Control::Colour(ColourFor::Surface));
    assert_eq!(e.picker, Some(ColourFor::Surface));
    // Right edge of the wheel: pure red, even from black.
    let c = (200, 200);
    e.on(
        down((200.0 + WHEEL_R, 200.0)),
        Some(Target::Wheel(ColourFor::Surface, c.0, c.1)),
    );
    up(&mut e, (0.0, 0.0));
    assert_eq!(e.colour_of(ColourFor::Surface), Some([255, 0, 0]));
    assert_eq!(obj(&e, id).material.colour, [1.0, 0.0, 0.0]);
    // Halfway along the strip: half as bright.
    e.on(
        down((150.0, 300.0)),
        Some(Target::Shade(ColourFor::Surface, 100, 100)),
    );
    up(&mut e, (0.0, 0.0));
    let r = e.colour_of(ColourFor::Surface).unwrap();
    assert!(
        (r[0] as i32 - 128).abs() <= 1 && r[1] == 0 && r[2] == 0,
        "{r:?}"
    );
    // Down to black and back up: the hue is kept for this picker.
    e.on(
        down((100.0, 300.0)),
        Some(Target::Shade(ColourFor::Surface, 100, 100)),
    );
    up(&mut e, (0.0, 0.0));
    assert_eq!(e.colour_of(ColourFor::Surface), Some([0, 0, 0]));
    e.on(
        down((200.0, 300.0)),
        Some(Target::Shade(ColourFor::Surface, 100, 100)),
    );
    up(&mut e, (0.0, 0.0));
    assert_eq!(e.colour_of(ColourFor::Surface), Some([255, 0, 0]));
    // Each picker keeps its own: the sky top is untouched.
    let top = e.colour_of(ColourFor::SkyTop).unwrap();
    e.on(
        down((200.0, 200.0 - WHEEL_R)),
        Some(Target::Wheel(ColourFor::SkyTop, c.0, c.1)),
    );
    up(&mut e, (0.0, 0.0));
    let t = e.colour_of(ColourFor::SkyTop).unwrap();
    assert_ne!(t, top);
    assert!(t[1] > t[0] && t[1] > t[2], "a quarter turn is green: {t:?}");
    assert_eq!(e.colour_of(ColourFor::Surface), Some([255, 0, 0]));
    // Each wheel drag is one undo step.
    e.undo();
    assert_eq!(e.colour_of(ColourFor::SkyTop), Some(top));
}

#[test]
fn number_typed_in_exactly() {
    let (mut e, _d) = open();
    e.selected = Some(sphere(&e));
    type_in(&mut e, Control::Shine, "40");
    assert_eq!(e.number(Control::Shine), Some(40.0));
    // Letters are ignored; Escape leaves it as it was.
    press(&mut e, Control::Shine);
    e.on(Input::Text("9x".into()), None);
    e.on(esc(), None);
    assert_eq!(e.number(Control::Shine), Some(40.0));
    assert!(e.entering.is_none());
    assert_eq!(e.tool, Some(Tool::Select), "Esc only ended the typing");
    // Clicking elsewhere uses what was typed.
    press(&mut e, Control::Gloss);
    e.on(Input::Text("30".into()), None);
    e.on(down((0.0, 0.0)), Some(Target::Control(Control::Mirror)));
    assert!((e.number(Control::Gloss).unwrap() - 30.0).abs() < 1e-3);
    // Out of range is held to the range.
    type_in(&mut e, Control::Gloss, "250");
    assert_eq!(e.number(Control::Gloss), Some(100.0));
}

#[test]
fn number_drag_and_scroll_nudge() {
    let (mut e, _d) = open();
    let id = sphere(&e);
    e.selected = Some(id);
    let y0 = obj(&e, id).at.pos.y;
    // A drag: every 4 px is a step; one undo for the whole drag.
    e.on(down((100.0, 50.0)), Some(Target::Control(Control::PosY)));
    for x in [104.0, 108.0, 112.0] {
        e.on(Input::Move { at: (x, 50.0) }, None);
    }
    up(&mut e, (112.0, 50.0));
    assert!(e.entering.is_none(), "a drag doesn't start typing");
    let y1 = obj(&e, id).at.pos.y;
    assert!((y1 - (y0 + 0.3)).abs() < 1e-4, "{y1}");
    e.undo();
    assert_eq!(obj(&e, id).at.pos.y, y0);
    // Scrolling: one step a notch, ten with Shift.
    let scroll = |e: &mut Editor, dy: f32, shift: bool| {
        e.on(
            Input::Scroll {
                at: (0.0, 0.0),
                delta: (0.0, dy),
                pixels: false,
                mods: mods(false, shift),
            },
            Some(Target::Control(Control::Fov)),
        );
    };
    let f0 = e.number(Control::Fov).unwrap();
    scroll(&mut e, 1.0, false);
    assert_eq!(e.number(Control::Fov), Some(f0 + 1.0));
    scroll(&mut e, -1.0, true);
    assert_eq!(e.number(Control::Fov), Some(f0 - 9.0));
    // A run of scrolls on one number is one undo step.
    e.undo();
    assert_eq!(e.number(Control::Fov), Some(f0));
}

#[test]
fn a_scroll_run_ends_at_a_press_or_a_pause() {
    let (mut e, _d) = open();
    let (ball, other) = (sphere(&e), ground(&e));
    let scroll = |e: &mut Editor| {
        e.on(
            Input::Scroll {
                at: (0.0, 0.0),
                delta: (0.0, 1.0),
                pixels: false,
                mods: Mods::default(),
            },
            Some(Target::Control(Control::PosX)),
        );
    };
    let x = |e: &Editor, id| obj(e, id).at.pos.x;
    // Scroll PosX on one object, click another's bead, scroll PosX again.
    e.selected = Some(ball);
    scroll(&mut e);
    scroll(&mut e);
    click(&mut e, Target::Object(other));
    scroll(&mut e);
    assert!((x(&e, ball) - 0.2).abs() < 1e-5 && (x(&e, other) - 0.1).abs() < 1e-5);
    // One Undo takes back only the second object's run.
    e.undo();
    assert_eq!(x(&e, other), 0.0);
    assert!((x(&e, ball) - 0.2).abs() < 1e-5, "the first run stays");
    e.undo();
    assert_eq!(x(&e, ball), 0.0);
    // A key between bursts ends the run too.
    e.selected = Some(ball);
    scroll(&mut e);
    e.on(key('v', false, false), None);
    scroll(&mut e);
    e.undo();
    assert!((x(&e, ball) - 0.1).abs() < 1e-5);
    // So does a pause.
    scroll(&mut e);
    let (r, at) = e.run.unwrap();
    e.run = Some((r, at - RUN_GAP));
    scroll(&mut e);
    e.undo();
    assert!((x(&e, ball) - 0.2).abs() < 1e-5);
}

// ---- New in Saf3D -------------------------------------------------------------

#[test]
fn click_picks_nearest_object() {
    let (mut e, _d) = open();
    // A big cube right behind the sphere.
    let cube = e.scene.as_mut().unwrap().add(
        ObjectKind::Shape(Shape::Cube),
        crate::scene::Transform {
            pos: Vec3::new(0.0, 1.0, -6.0),
            size: Vec3::splat(3.0),
            ..Default::default()
        },
        crate::scene::presets::preset("Gold").unwrap(),
    );
    let s = scr(&e, Vec3::new(0.0, 1.0, 0.0));
    e.on(down(s), None);
    up(&mut e, s);
    assert_eq!(e.selected, Some(sphere(&e)), "the nearer one");
    // Beside the sphere: the cube's front face behind it.
    let s = scr(&e, Vec3::new(2.5, 1.0, -3.0));
    e.on(down(s), None);
    up(&mut e, s);
    assert_eq!(e.selected, Some(cube));
    // Low in the view: the endless ground.
    e.on(down((400.0, 590.0)), None);
    up(&mut e, (400.0, 590.0));
    assert_eq!(e.selected, Some(ground(&e)));
    // Hidden things can't be picked.
    e.scene.as_mut().unwrap().get_mut(cube).unwrap().visible = false;
    let s = scr(&e, Vec3::new(2.5, 1.0, -3.0));
    e.on(down(s), None);
    up(&mut e, s);
    assert_ne!(e.selected, Some(cube));
}

#[test]
fn click_picks_text_by_its_letters() {
    let (mut e, _d) = open();
    let id = e.scene.as_mut().unwrap().add(
        ObjectKind::Text(crate::scene::TextSpec {
            text: "I".into(),
            ..Default::default()
        }),
        crate::scene::Transform {
            pos: Vec3::new(-2.5, 1.0, 0.0),
            ..Default::default()
        },
        crate::scene::presets::preset("Gold").unwrap(),
    );
    // Just beside the letter (it is about 0.33 wide): not the text. Tried
    // first, while nothing's gizmo is in the way.
    let s = scr(&e, Vec3::new(-2.5 + 0.3, 1.0, 0.0));
    e.on(down(s), None);
    up(&mut e, s);
    assert_ne!(e.selected, Some(id));
    let s = scr(&e, Vec3::new(-2.5, 1.0, 0.0));
    e.on(down(s), None);
    up(&mut e, s);
    assert_eq!(e.selected, Some(id));
}

#[test]
fn click_sky_deselects() {
    let (mut e, _d) = open();
    e.selected = Some(sphere(&e));
    e.on(down((400.0, 20.0)), None);
    up(&mut e, (400.0, 20.0));
    assert_eq!(e.selected, None);
}

#[test]
fn gizmo_hits_come_before_picking() {
    let (mut e, _d) = open();
    let id = sphere(&e);
    e.selected = Some(id);
    let p0 = obj(&e, id).at.pos;
    // On the up arrow, over the sphere's own surface.
    let from = scr(&e, p0 + Vec3::Y * 0.3);
    let to = scr(&e, p0 + Vec3::Y * 0.8);
    e.on(down(from), None);
    e.on(Input::Move { at: to }, None);
    up(&mut e, to);
    let p = obj(&e, id).at.pos;
    assert!(
        (p - (p0 + Vec3::Y * 0.5)).length() < 1e-2,
        "moved up only: {p:?}"
    );
    // Turn tool: a ring turns it.
    e.on(key('r', false, false), None);
    assert_eq!(e.gizmo_mode(), Some(gizmo::Mode::Turn));
    e.on(key('s', false, false), None);
    assert_eq!(e.gizmo_mode(), Some(gizmo::Mode::Size));
    // Size tool: the up box doubles its height.
    let from = scr(&e, p + Vec3::Y * 0.5);
    let to = scr(&e, p + Vec3::Y * 1.0);
    e.on(down(from), None);
    e.on(Input::Move { at: to }, None);
    up(&mut e, to);
    let s = obj(&e, id).at.size;
    assert!((s - Vec3::new(1.0, 2.0, 1.0)).length() < 1e-3, "{s:?}");
    assert_eq!(obj(&e, id).at.pos, p, "sizing doesn't move it");
}

#[test]
fn add_sphere_lands_on_ground_and_is_selected() {
    let (mut e, _d) = open();
    e.view = View {
        target: Vec3::new(2.0, 0.0, -1.0),
        yaw: 0.0,
        pitch: -30.0,
        dist: 8.0,
        fov: 50.0,
        through: None,
    };
    let n = scene(&e).objects.len();
    click(&mut e, Target::Add(AddItem::Shape(Shape::Sphere)));
    let s = scene(&e);
    assert_eq!(s.objects.len(), n + 1);
    let o = s.objects.last().unwrap();
    assert_eq!(e.selected, Some(o.id));
    assert!(
        (o.at.pos - Vec3::new(2.0, 1.0, -1.0)).length() < 1e-3,
        "{:?}",
        o.at.pos
    );
    assert_eq!(o.at.size, Vec3::ONE);
    assert_eq!(o.material.name, "Plastic");
    // Looking level, the centre ray misses the ground: 6 ahead.
    e.view.pitch = 0.0;
    let ahead = e.view.ray_at((WIN.0 / 2.0, WIN.1 / 2.0), WIN).at(6.0);
    click(&mut e, Target::Add(AddItem::Shape(Shape::Cube)));
    let o = scene(&e).objects.last().unwrap();
    assert!((o.at.pos - Vec3::new(ahead.x, 1.0, ahead.z)).length() < 1e-3);
    // Flat things lie on the ground; a torus rests on its tube.
    click(&mut e, Target::Add(AddItem::Shape(Shape::Disc)));
    assert_eq!(scene(&e).objects.last().unwrap().at.pos.y, 0.0);
    click(
        &mut e,
        Target::Add(AddItem::Shape(Shape::Torus { minor: 0.3 })),
    );
    let o = scene(&e).objects.last().unwrap();
    assert!((o.at.pos.y - 0.3).abs() < 1e-6);
    // Ground is sand, water is water, a light floats 3 up.
    click(&mut e, Target::Add(AddItem::Shape(Shape::Ground)));
    assert_eq!(scene(&e).objects.last().unwrap().material.name, "Sand");
    click(&mut e, Target::Add(AddItem::Shape(Shape::Water)));
    assert_eq!(scene(&e).objects.last().unwrap().material.name, "Water");
    click(&mut e, Target::Add(AddItem::Light));
    let o = scene(&e).objects.last().unwrap();
    assert!(matches!(o.kind, ObjectKind::Light(_)));
    assert!((o.at.pos.y - 3.0).abs() < 1e-6);
    assert_eq!(e.selected, Some(o.id));
    // Each add is one undo step.
    e.undo();
    assert_eq!(scene(&e).objects.len(), n + 6);
}

#[test]
fn move_drag_records_one_undo() {
    let (mut e, _d) = open();
    let id = sphere(&e);
    let before = scene(&e).clone();
    let s = scr(&e, Vec3::new(0.0, 1.0, 0.0));
    e.on(down(s), None);
    assert_eq!(e.selected, Some(id));
    for i in 1..=5 {
        e.on(
            Input::Move {
                at: (s.0 + 10.0 * i as f32, s.1),
            },
            None,
        );
    }
    up(&mut e, (s.0 + 50.0, s.1));
    let p = obj(&e, id).at.pos;
    assert!(p.x > 0.3, "{p:?}");
    assert!((p.y - 1.0).abs() < 1e-4, "keeps its height");
    e.undo();
    assert_eq!(scene(&e), &before, "one step back is the start");
    e.redo();
    assert_eq!(obj(&e, id).at.pos, p);
    // Ground can be picked but isn't slid about.
    let g = ground(&e);
    let at = (400.0, 590.0);
    let gp = obj(&e, g).at.pos;
    e.on(down(at), None);
    e.on(Input::Move { at: (450.0, 580.0) }, None);
    up(&mut e, (450.0, 580.0));
    assert_eq!(e.selected, Some(g));
    assert_eq!(obj(&e, g).at.pos, gp);
}

#[test]
fn delete_with_nothing_selected_does_nothing() {
    let (mut e, _d) = open();
    let before = scene(&e).clone();
    e.on(plain(Key::Delete), None);
    e.on(plain(Key::Backspace), None);
    assert_eq!(scene(&e), &before);
    e.undo();
    assert_eq!(scene(&e), &before, "nothing was recorded");
    // With something selected, Backspace deletes it.
    let id = sphere(&e);
    e.selected = Some(id);
    e.on(plain(Key::Backspace), None);
    assert!(scene(&e).get(id).is_none());
    assert_eq!(e.selected, None);
    e.undo();
    assert!(scene(&e).get(id).is_some());
}

#[test]
fn ctrl_d_duplicates_selected() {
    let (mut e, _d) = open();
    e.on(key('d', true, false), None);
    assert_eq!(scene(&e).objects.len(), 2, "nothing selected: nothing");
    let id = sphere(&e);
    e.selected = Some(id);
    e.on(key('d', true, false), None);
    let s = scene(&e);
    assert_eq!(s.objects.len(), 3);
    let copy = s.objects.last().unwrap();
    assert_eq!(e.selected, Some(copy.id));
    assert_ne!(copy.id, id);
    assert_eq!(copy.material, obj(&e, id).material);
    e.undo();
    assert_eq!(scene(&e).objects.len(), 2);
}

#[test]
fn object_menu_actions() {
    let (mut e, _d) = open();
    let id = sphere(&e);
    click(&mut e, Target::ObjectMenu(id, ObjectAction::Hide));
    assert!(!obj(&e, id).visible);
    click(&mut e, Target::ObjectMenu(id, ObjectAction::Hide));
    assert!(obj(&e, id).visible);
    click(&mut e, Target::ObjectMenu(id, ObjectAction::Rename));
    e.on(Input::Text(" Ball".into()), None);
    e.on(plain(Key::Enter), None);
    assert_eq!(obj(&e, id).name, "Sphere Ball", "typing adds to the name");
    click(&mut e, Target::ObjectMenu(id, ObjectAction::EditMaterial));
    assert!(e.material_open && e.tool_open);
    assert_eq!(e.selected, Some(id));
    // A preset and a pattern.
    let glass = crate::scene::presets::builtin_presets()
        .iter()
        .position(|m| m.name == "Glass")
        .unwrap();
    press(&mut e, Control::Preset(glass));
    assert_eq!(obj(&e, id).material.name, "Glass");
    press(&mut e, Control::Pattern(crate::scene::Pattern::Marble));
    assert_eq!(obj(&e, id).material.pattern, crate::scene::Pattern::Marble);
    e.on(esc(), None);
    assert!(!e.material_open, "Esc goes back to the object pill");
    click(&mut e, Target::ObjectMenu(id, ObjectAction::Delete));
    assert!(scene(&e).get(id).is_none());
}

#[test]
fn save_as_preset() {
    let (mut e, d) = open();
    e.selected = Some(sphere(&e));
    press(&mut e, Control::SavePreset);
    assert!(e.naming_preset.is_some());
    e.on(Input::Text("Shiny".into()), None);
    e.on(plain(Key::Enter), None);
    assert!(e.naming_preset.is_none());
    let kept = crate::scene::presets::user_presets(d.path());
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].name, "Shiny");
    assert_eq!(e.user_presets, kept);
    let n = crate::scene::presets::builtin_presets().len();
    e.selected = Some(ground(&e));
    press(&mut e, Control::Preset(n));
    assert_eq!(obj(&e, ground(&e)).material.name, "Shiny");
}

#[test]
fn look_through_moves_camera() {
    let (mut e, _d) = open();
    let cam0 = scene(&e).camera.clone();
    press(&mut e, Control::LookThrough);
    assert!(e.look_through);
    assert!((e.view.to_camera().pos - cam0.pos).length() < 1e-3);
    // The view frames the render guide, at the render's shape; the camera
    // keeps its own field of view.
    let (w, h) = scene(&e).render_size;
    assert_eq!(e.view.through, Some(w as f32 / h as f32));
    press(&mut e, Control::SizePreset(2));
    let (w, h) = scene(&e).render_size;
    assert_eq!(e.view.through, Some(w as f32 / h as f32));
    assert_eq!(e.view.to_camera().fov, cam0.fov);
    e.undo();
    // A right-drag orbits, and the camera goes with it.
    e.on(right_down((400.0, 300.0)), None);
    e.on(Input::Move { at: (460.0, 280.0) }, None);
    e.on(
        Input::Up {
            at: (460.0, 280.0),
            button: Button::Secondary,
        },
        None,
    );
    let cam = scene(&e).camera.clone();
    assert_ne!(cam, cam0);
    assert_eq!(cam, e.view.to_camera());
    // So does Ctrl+scroll (zoom) and a quick view.
    e.on(
        Input::Scroll {
            at: (400.0, 300.0),
            delta: (0.0, 3.0),
            pixels: false,
            mods: mods(true, false),
        },
        None,
    );
    assert_eq!(scene(&e).camera, e.view.to_camera());
    e.undo();
    assert_eq!(scene(&e).camera, cam, "the zoom was one step");
    e.undo();
    assert_eq!(scene(&e).camera, cam0, "the drag was one step");
    // Turned off, navigation leaves the camera alone.
    press(&mut e, Control::LookThrough);
    assert!(!e.look_through);
    assert_eq!(e.view.through, None);
    let c = scene(&e).camera.clone();
    press(&mut e, Control::QuickView(Quick::Top));
    assert_eq!(scene(&e).camera, c);
}

#[test]
fn camera_from_view_copies() {
    let (mut e, _d) = open();
    let cam0 = scene(&e).camera.clone();
    e.view.orbit(40.0, -20.0);
    press(&mut e, Control::CameraFromView);
    assert_eq!(scene(&e).camera, e.view.to_camera());
    assert!(!e.look_through);
    e.undo();
    assert_eq!(scene(&e).camera, cam0);
}

#[test]
fn frame_selection_centres_it() {
    let (mut e, _d) = open();
    let id = sphere(&e);
    e.scene.as_mut().unwrap().get_mut(id).unwrap().at.pos = Vec3::new(5.0, 1.0, -3.0);
    e.selected = Some(id);
    e.on(key('f', false, false), None);
    assert!((e.view.target - Vec3::new(5.0, 1.0, -3.0)).length() < 1e-4);
}

#[test]
fn typed_position_exact() {
    let (mut e, _d) = open();
    let id = sphere(&e);
    e.selected = Some(id);
    type_in(&mut e, Control::PosX, "1.25");
    type_in(&mut e, Control::PosY, "-0.3");
    type_in(&mut e, Control::TurnY, "33.3");
    type_in(&mut e, Control::SizeZ, "0.7");
    let at = &obj(&e, id).at;
    assert_eq!((at.pos.x, at.pos.y), (1.25, -0.3));
    assert_eq!(at.turn.y, 33.3);
    assert_eq!(at.size.z, 0.7);
    assert_eq!(e.number(Control::PosX), Some(1.25));
    e.undo();
    e.undo();
    e.undo();
    let at = &obj(&e, id).at;
    assert_eq!((at.pos.x, at.pos.y), (1.25, 1.0));
    // Nothing selected: no object numbers.
    e.selected = None;
    assert_eq!(e.number(Control::PosX), None);
}

#[test]
fn render_size_over_cap_refused() {
    let (mut e, _d) = open();
    let fx = type_in(&mut e, Control::RenderW, "9000");
    assert!(fx.contains(&Effect::Note(TOO_BIG.into())), "{fx:?}");
    assert_eq!(
        TOO_BIG,
        "That's too big to render (largest is 8192 × 8192)."
    );
    assert_eq!(scene(&e).render_size, (1920, 1080));
    type_in(&mut e, Control::RenderH, "8192");
    assert_eq!(scene(&e).render_size, (1920, 8192));
    type_in(&mut e, Control::RenderW, "3");
    assert_eq!(scene(&e).render_size.0, 16, "held to the smallest");
    // Presets and quality.
    click(&mut e, Target::SceneMenu(SceneAction::RenderSize));
    assert!(e.sizes_open);
    press(&mut e, Control::SizePreset(1));
    assert_eq!(scene(&e).render_size, (1280, 720));
    press(&mut e, Control::Quality(Quality::Best));
    assert_eq!(scene(&e).quality, Quality::Best);
    assert_eq!(RENDER_SIZES[0], (1920, 1080));
}

#[test]
fn render_starts_with_new_generation() {
    let (mut e, _d) = open();
    let g0 = e.render.generation;
    let fx = e.on(key('r', true, false), None);
    assert_eq!(fx, vec![Effect::StartRender(g0 + 1, scene(&e).clone())]);
    assert!(e.render.running && e.render.showing);
    let fx = click(&mut e, Target::SceneMenu(SceneAction::Render));
    assert!(
        matches!(fx[..], [Effect::StartRender(g, _)] if g == g0 + 2),
        "{fx:?}"
    );
    // Frames from the older render are refused.
    assert!(!e.accept_frame(g0 + 1, frame(false)));
    assert!(e.accept_frame(g0 + 2, frame(false)));
    assert_eq!(e.render.latest, Some(frame(false)));
}

#[test]
fn edit_during_render_stops_it() {
    let (mut e, _d) = open();
    e.on(key('r', true, false), None);
    let g = e.render.generation;
    assert!(e.accept_frame(g, frame(false)));
    e.selected = Some(sphere(&e));
    let fx = type_in(&mut e, Control::PosX, "2");
    assert_eq!(fx, vec![Effect::StopRender]);
    assert!(!e.render.running);
    assert!(e.render.showing, "the last frame stays up");
    assert_eq!(e.render.latest, Some(frame(false)));
    // A late frame from the stopped render doesn't restart it.
    assert!(!e.accept_frame(g, frame(false)));
    assert!(!e.render.running);
    // A second edit has nothing more to stop.
    let fx = type_in(&mut e, Control::PosX, "3");
    assert!(fx.is_empty(), "{fx:?}");
    // Clicking the view goes back to editing.
    e.on(down((400.0, 20.0)), None);
    assert!(!e.render.showing);
    assert!(!e.accept_frame(g, frame(true)), "no late frame reopens it");
    assert!(!e.render.showing);
}

#[test]
fn escape_order() {
    let (mut e, _d) = open();
    e.on(key('r', true, false), None);
    click(&mut e, Target::SceneBead);
    assert_eq!(e.menu, Some(Target::SceneBead));
    assert!(e.render.running);
    // Pill.
    assert!(e.on(esc(), None).is_empty());
    assert_eq!(e.menu, None);
    assert!(e.render.running);
    // Render.
    assert_eq!(e.on(esc(), None), vec![Effect::StopRender]);
    assert!(!e.render.running && e.render.showing);
    // Render view.
    assert!(e.on(esc(), None).is_empty());
    assert!(!e.render.showing);
    assert_eq!(e.tool, Some(Tool::Select));
    // Tool.
    e.on(esc(), None);
    assert_eq!(e.tool, None);
}

#[test]
fn edit_keys_wait_while_the_render_shows() {
    let (mut e, _d) = open();
    let id = sphere(&e);
    e.selected = Some(id);
    e.on(key('d', true, false), None);
    let id = e.selected.unwrap();
    e.on(key('r', true, false), None);
    let g = e.render.generation;
    assert!(e.accept_frame(g, frame(true)));
    assert!(e.render.showing);
    let (before, view) = (scene(&e).clone(), e.view);
    for i in [
        key('z', true, false),
        key('y', true, false),
        key('z', true, true),
        key('d', true, false),
        key('f', false, false),
        plain(Key::Delete),
        plain(Key::Backspace),
    ] {
        e.on(i, None);
    }
    assert_eq!(scene(&e), &before, "the hidden scene is untouched");
    assert_eq!(e.view, view);
    assert_eq!(e.selected, Some(id));
    // Ctrl+R still renders again, Esc still leaves.
    e.on(key('r', true, false), None);
    assert!(e.render.running && e.render.generation > g);
    e.on(esc(), None);
    e.on(esc(), None);
    assert!(!e.render.showing);
    // Back in the editor the keys work again.
    e.on(plain(Key::Delete), None);
    assert!(scene(&e).get(id).is_none());
}

#[test]
fn render_view_buttons() {
    let (mut e, _d) = open();
    press(&mut e, Control::RenderGo);
    assert!(e.render.running);
    assert_eq!(press(&mut e, Control::RenderStop), vec![Effect::StopRender]);
    assert!(e.render.showing);
    let fx = press(&mut e, Control::RenderSave);
    assert!(
        fx.iter().any(|f| matches!(f, Effect::Note(_))),
        "nothing to save yet"
    );
    let g = e.render.generation;
    e.on(key('r', true, false), None);
    assert!(e.accept_frame(g + 1, frame(true)));
    assert!(!e.render.running);
    assert_eq!(
        press(&mut e, Control::RenderSave),
        vec![Effect::PickSave {
            name: "Untitled scene.png".into()
        }]
    );
    press(&mut e, Control::RenderBack);
    assert!(!e.render.showing);
}

#[test]
fn tool_bead_twice_closes_pill() {
    let (mut e, _d) = open();
    e.on(down((0.0, 0.0)), Some(Target::Tool(Tool::Sky)));
    assert!(e.tool_open && e.tool == Some(Tool::Sky));
    e.on(down((0.0, 0.0)), Some(Target::Tool(Tool::Sky)));
    assert!(!e.tool_open, "second click closes");
    assert_eq!(e.tool, Some(Tool::Sky), "the tool stays chosen");
    e.on(down((0.0, 0.0)), Some(Target::Tool(Tool::Sky)));
    assert!(e.tool_open, "third click opens again");
    e.on(down((0.0, 0.0)), Some(Target::Tool(Tool::Camera)));
    assert!(e.tool_open && e.tool == Some(Tool::Camera));
}

#[test]
fn new_with_scene_open_spawns() {
    let (mut e, _d) = ed();
    // With nothing open, New makes the scene right here.
    let fx = click(&mut e, Target::Start(StartAction::New));
    assert!(fx.is_empty(), "{fx:?}");
    assert!(e.scene.is_some());
    let fx = click(&mut e, Target::SceneMenu(SceneAction::New));
    assert_eq!(fx, vec![Effect::Spawn(vec!["--new".to_string()])]);
    assert_eq!(e.menu, None);
}

#[test]
fn sun_dome_drag_sets_sun() {
    let (mut e, _d) = open();
    // Straight up from the dome's centre, halfway out: az 180, el 45.
    e.on(down((100.0, 50.0)), Some(Target::SunDome(100, 100, 100)));
    up(&mut e, (100.0, 50.0));
    let sky = &scene(&e).sky;
    assert!(
        (sky.sun_azimuth - 180.0).abs() < 1e-3,
        "{}",
        sky.sun_azimuth
    );
    assert!((sky.sun_elevation - 45.0).abs() < 1e-3);
    for (az, el) in [(0.0, 10.0), (90.0, 60.0), (300.0, 30.0)] {
        let p = dome_point(az, el, (50.0, 60.0), 40.0);
        let (a, b) = dome_angles((50.0, 60.0), 40.0, p);
        assert!((a - az).abs() < 1e-3 && (b - el).abs() < 1e-3, "{a} {b}");
    }
}

#[test]
fn undo_keeps_at_least_100_steps() {
    let (mut e, _d) = open();
    e.selected = Some(sphere(&e));
    for i in 0..120 {
        type_in(&mut e, Control::PosX, &format!("{}", i + 1));
    }
    for _ in 0..100 {
        e.undo();
    }
    assert_eq!(e.number(Control::PosX), Some(20.0));
}

#[test]
fn rename_scene_types_confirms_and_undoes_once() {
    let (mut e, _d) = open();
    let old = scene(&e).name.clone();
    click(&mut e, Target::SceneMenu(SceneAction::Rename));
    assert!(e.renaming.is_some());
    // Typing starts from the old name; clear it first.
    assert_eq!(e.renaming.as_ref().unwrap().1, old);
    for _ in 0..old.chars().count() {
        e.on(plain(Key::Backspace), None);
    }
    e.on(Input::Text("  Beach day ".into()), None);
    e.on(plain(Key::Enter), None);
    assert!(e.renaming.is_none());
    assert_eq!(scene(&e).name, "Beach day");
    assert!(e.due_save(true).is_some(), "autosave is due");
    e.undo();
    assert_eq!(scene(&e).name, old, "one undo step");
    e.redo();
    assert_eq!(scene(&e).name, "Beach day");
}

#[test]
fn rename_scene_esc_empty_click_away_and_cap() {
    let (mut e, _d) = open();
    let old = scene(&e).name.clone();
    click(&mut e, Target::SceneMenu(SceneAction::Rename));
    e.on(Input::Text("zzz".into()), None);
    e.on(esc(), None);
    assert!(e.renaming.is_none());
    assert_eq!(scene(&e).name, old, "Esc cancels");
    // Emptied: keeps the old name, and no undo step.
    click(&mut e, Target::SceneMenu(SceneAction::Rename));
    for _ in 0..old.chars().count() + 3 {
        e.on(plain(Key::Backspace), None);
    }
    e.on(plain(Key::Enter), None);
    assert_eq!(scene(&e).name, old);
    assert!(e.undo.is_empty());
    // Click away confirms.
    click(&mut e, Target::SceneMenu(SceneAction::Rename));
    e.on(Input::Text("!".into()), None);
    click(&mut e, Target::SceneBead);
    assert_eq!(scene(&e).name, format!("{old}!"));
    // Capped at 60 characters.
    click(&mut e, Target::SceneMenu(SceneAction::Rename));
    e.on(Input::Text("x".repeat(100)), None);
    e.on(plain(Key::Enter), None);
    assert_eq!(scene(&e).name.chars().count(), 60);
}

#[test]
fn renamed_scene_shows_in_gallery_after_save() {
    let (mut e, _d) = open();
    click(&mut e, Target::SceneMenu(SceneAction::Rename));
    for _ in 0..40 {
        e.on(plain(Key::Backspace), None);
    }
    e.on(Input::Text("Harbor".into()), None);
    e.on(plain(Key::Enter), None);
    let job = e.due_save(true).unwrap();
    e.store.save(&job.id, &job.scene, None).unwrap();
    e.close_scene();
    assert_eq!(e.recent[0].name, "Harbor");
}

// ---- Text, logos and pictures ------------------------------------------------

use crate::geom::{Geom, geom_of};
use crate::io::assets;
use crate::scene::{Align, BevelStyle, LogoSpec, PictureSpec, TextSpec};

fn spec(e: &Editor, id: u64) -> &TextSpec {
    match &obj(e, id).kind {
        ObjectKind::Text(t) => t,
        k => panic!("not text: {k:?}"),
    }
}

fn shift_enter() -> Input {
    Input::Key {
        key: Key::Enter,
        mods: mods(false, true),
        down: true,
    }
}

/// The lowest y of an object's real bounds, at its size (no turn).
fn bottom(o: &crate::scene::Object) -> f32 {
    let lo = match geom_of(&o.kind).expect("has geometry") {
        Geom::Mesh(m) => m.bounds().0.y,
        Geom::Picture(p) => -p.half.y,
        Geom::Prim(_) | Geom::Blobs(_) => panic!("a primitive"),
    };
    o.at.pos.y + lo * o.at.size.y
}

/// Adds a text (Add, then Text) and returns its id.
fn add_text(e: &mut Editor) -> u64 {
    click(e, Target::Add(AddItem::Text));
    e.selected.unwrap()
}

#[test]
fn add_text_defaults_and_selects() {
    let (mut e, _d) = open();
    let n = scene(&e).objects.len();
    e.set_tool(Some(Tool::Add));
    let fx = click(&mut e, Target::Add(AddItem::Text));
    assert!(fx.iter().all(|f| !matches!(f, Effect::PickOpen(_))));
    let o = scene(&e).objects.last().unwrap();
    assert_eq!(o.kind, ObjectKind::Text(TextSpec::default()));
    assert_eq!(o.name, "Text");
    assert_eq!(o.material.name, "Gold");
    assert_eq!(e.selected, Some(o.id));
    assert!(o.at.pos.y > 0.1, "lifted: {}", o.at.pos.y);
    assert!(bottom(o).abs() < 1e-4, "rests on y = 0: {}", bottom(o));
    e.undo();
    assert_eq!(scene(&e).objects.len(), n, "one undo step");
}

#[test]
fn logo_and_picture_ask_for_a_file() {
    let (mut e, _d) = open();
    let n = scene(&e).objects.len();
    let fx = click(&mut e, Target::Add(AddItem::Logo));
    assert!(fx.contains(&Effect::PickOpen(OpenFor::Logo)), "{fx:?}");
    let fx = click(&mut e, Target::Add(AddItem::Picture));
    assert!(fx.contains(&Effect::PickOpen(OpenFor::Picture)), "{fx:?}");
    assert_eq!(scene(&e).objects.len(), n, "nothing added yet");
}

#[test]
fn typing_text_commits_once() {
    let (mut e, _d) = open();
    let id = add_text(&mut e);
    e.set_tool(Some(Tool::Size));
    press(&mut e, Control::TextEdit);
    assert_eq!(e.typing.as_deref(), Some("Text"), "starts from the text");
    e.on(Input::Text("Hi".into()), None);
    assert_eq!(e.typing.as_deref(), Some("Hi"), "the first key replaces it");
    assert_eq!(spec(&e, id).text, "Hi", "shown live");
    // Letters never reach the tool shortcuts.
    e.on(key('v', false, false), None);
    assert_eq!(e.tool, Some(Tool::Size));
    e.on(shift_enter(), None);
    e.on(Input::Text("yo".into()), None);
    e.on(plain(Key::Enter), None);
    assert!(e.typing.is_none());
    assert_eq!(spec(&e, id).text, "Hi\nyo");
    e.undo();
    assert_eq!(spec(&e, id).text, "Text", "one undo step");
    e.redo();
    assert_eq!(spec(&e, id).text, "Hi\nyo");
    // The first Backspace takes only the last character (R28).
    press(&mut e, Control::TextEdit);
    e.on(plain(Key::Backspace), None);
    assert_eq!(e.typing.as_deref(), Some("Hi\ny"));
    assert_eq!(spec(&e, id).text, "Hi\ny");
    // Delete deletes a character too, never the object; Ctrl+Z waits.
    let steps = e.undo.len();
    e.on(plain(Key::Delete), None);
    assert_eq!(e.typing.as_deref(), Some("Hi\n"));
    assert!(scene(&e).get(id).is_some());
    e.on(key('z', true, false), None);
    assert_eq!(e.typing.as_deref(), Some("Hi\n"));
    assert_eq!(spec(&e, id).text, "Hi\n");
    assert_eq!(e.undo.len(), steps);
    // Emptied: a note, and the old text stays (no undo step).
    for _ in 0..5 {
        e.on(plain(Key::Backspace), None);
    }
    assert_eq!(e.typing.as_deref(), Some(""));
    let fx = e.on(plain(Key::Enter), None);
    assert!(
        fx.contains(&Effect::Note("Text can't be empty.".into())),
        "{fx:?}"
    );
    assert!(e.typing.is_none());
    assert_eq!(spec(&e, id).text, "Hi\nyo");
    // Esc cancels.
    press(&mut e, Control::TextEdit);
    e.on(Input::Text("Zzz".into()), None);
    e.on(plain(Key::Backspace), None);
    assert_eq!(spec(&e, id).text, "Zz");
    e.on(esc(), None);
    assert!(e.typing.is_none());
    assert_eq!(spec(&e, id).text, "Hi\nyo");
    assert_eq!(e.tool, Some(Tool::Size), "Esc only stopped the typing");
    e.undo();
    assert_eq!(spec(&e, id).text, "Text", "neither left an undo step");
    // Clicking away keeps what was typed.
    e.redo();
    press(&mut e, Control::TextEdit);
    e.on(Input::Text("Away".into()), None);
    click(&mut e, Target::SceneBead);
    assert!(e.typing.is_none());
    assert_eq!(spec(&e, id).text, "Away");
    // Shift+Enter first starts a second line under the text (R35).
    press(&mut e, Control::TextEdit);
    e.on(shift_enter(), None);
    assert_eq!(e.typing.as_deref(), Some("Away\n"));
    e.on(Input::Text("two".into()), None);
    e.on(plain(Key::Enter), None);
    assert_eq!(spec(&e, id).text, "Away\ntwo");
}

#[test]
fn text_cap_1000() {
    let (mut e, _d) = open();
    let id = add_text(&mut e);
    press(&mut e, Control::TextEdit);
    e.on(Input::Text("a".repeat(999)), None);
    e.on(Input::Text("bcd".into()), None);
    e.on(shift_enter(), None);
    assert_eq!(e.typing.as_ref().unwrap().chars().count(), 1000);
    e.on(plain(Key::Enter), None);
    assert_eq!(spec(&e, id).text, format!("{}b", "a".repeat(999)));
}

#[test]
fn bevel_and_numbers_apply() {
    let (mut e, _d) = open();
    let id = add_text(&mut e);
    let steps = e.undo.len();
    press(&mut e, Control::BevelStyle(Side::Front, BevelStyle::Chisel));
    assert_eq!(spec(&e, id).front.style, BevelStyle::Chisel);
    assert_eq!(e.undo.len(), steps + 1, "one undo step");
    e.set_number(Control::BevelSize(Side::Front), 0.1);
    assert!((spec(&e, id).front.size - 0.1).abs() < 1e-6);
    e.set_number(Control::BevelSize(Side::Back), 1.0);
    assert_eq!(spec(&e, id).back.size, 0.2);
    press(&mut e, Control::BevelStyle(Side::Back, BevelStyle::Step));
    assert_eq!(spec(&e, id).back.style, BevelStyle::Step);
    e.set_number(Control::Depth, 9.0);
    assert_eq!(spec(&e, id).depth, 5.0);
    e.set_number(Control::Depth, 0.0);
    assert_eq!(spec(&e, id).depth, 0.01);
    e.set_number(Control::LetterSpacing, -1.0);
    assert_eq!(spec(&e, id).spacing, -0.3);
    e.set_number(Control::LetterSpacing, 2.0);
    assert_eq!(spec(&e, id).spacing, 1.0);
    e.set_number(Control::LineSpacing, 0.1);
    assert_eq!(spec(&e, id).line_spacing, 0.5);
    e.set_number(Control::LineSpacing, 10.0);
    assert_eq!(spec(&e, id).line_spacing, 3.0);
    press(&mut e, Control::Bold);
    press(&mut e, Control::Italic);
    press(&mut e, Control::Align(Align::Left));
    let t = spec(&e, id);
    assert!(!t.bold && t.italic);
    assert_eq!(t.align, Align::Left);
    // A logo takes the depth and bevels, not the text's settings.
    let logo = e.scene.as_mut().unwrap().add(
        ObjectKind::Logo(LogoSpec {
            asset: "0000000000000000-1.svg".into(),
            depth: 0.3,
            front: TextSpec::default().front,
            back: TextSpec::default().back,
        }),
        Default::default(),
        crate::scene::presets::preset("Chrome").unwrap(),
    );
    e.selected = Some(logo);
    e.set_number(Control::Depth, 1.5);
    press(&mut e, Control::BevelStyle(Side::Front, BevelStyle::Step));
    e.set_number(Control::BevelSize(Side::Back), 0.05);
    match &obj(&e, logo).kind {
        ObjectKind::Logo(l) => {
            assert_eq!(l.depth, 1.5);
            assert_eq!(l.front.style, BevelStyle::Step);
            assert!((l.back.size - 0.05).abs() < 1e-6);
        }
        k => panic!("{k:?}"),
    }
    assert_eq!(e.number(Control::LetterSpacing), None);
    // A sphere has none of them.
    e.selected = Some(sphere(&e));
    assert_eq!(e.number(Control::Depth), None);
    assert_eq!(e.number(Control::BevelSize(Side::Front)), None);
}

#[test]
fn font_search_filters() {
    let (mut e, _d) = open();
    let id = add_text(&mut e);
    e.set_tool(Some(Tool::Select));
    e.families = vec![
        "Inter".into(),
        "Noto Sans".into(),
        "Noto Serif".into(),
        "Mono".into(),
    ];
    press(&mut e, Control::Font);
    assert!(e.font_search.is_some());
    assert_eq!(e.font_matches().len(), 4);
    e.on(Input::Text("serif".into()), None);
    assert_eq!(e.font_matches(), vec![2]);
    // Letters go to the search, not to tool shortcuts.
    e.on(key('s', false, false), None);
    assert_eq!(e.tool, Some(Tool::Select));
    e.on(plain(Key::Backspace), None);
    assert_eq!(e.font_search.as_ref().unwrap().query, "seri");
    let steps = e.undo.len();
    e.on(plain(Key::Enter), None);
    assert_eq!(spec(&e, id).font, "Noto Serif");
    assert!(e.font_search.is_none());
    assert_eq!(e.undo.len(), steps + 1, "one undo step");
    // Click the font row again: the list closes.
    press(&mut e, Control::Font);
    press(&mut e, Control::Font);
    assert!(e.font_search.is_none());
    press(&mut e, Control::Font);
    e.on(down((0.0, 0.0)), Some(Target::FontPick(3)));
    assert_eq!(spec(&e, id).font, "Mono");
    assert!(e.font_search.is_none());
    // Esc closes the list and nothing else.
    press(&mut e, Control::Font);
    e.on(esc(), None);
    assert!(e.font_search.is_none());
    assert_eq!(e.tool, Some(Tool::Select));
}

const SQUARE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect x="1" y="1" width="8" height="4"/></svg>"#;

#[test]
fn add_logo_from_svg() {
    assets::test_dir();
    let (mut e, _d) = open();
    let n = scene(&e).objects.len();
    assert_eq!(e.add_logo("star.svg", SQUARE_SVG), Ok(()));
    let o = scene(&e).objects.last().unwrap();
    assert_eq!(o.name, "star");
    assert_eq!(e.selected, Some(o.id));
    assert_eq!(o.material.name, "Chrome");
    let ObjectKind::Logo(l) = &o.kind else {
        panic!("{:?}", o.kind)
    };
    assert_eq!(l.depth, 0.3);
    assert_eq!((l.front.style, l.front.size), (BevelStyle::Round, 0.04));
    assert_eq!((l.back.style, l.back.size), (BevelStyle::Flat, 0.0));
    assert_eq!(
        std::fs::read(assets::path(&l.asset).expect("kept")).unwrap(),
        SQUARE_SVG
    );
    assert!(bottom(o).abs() < 1e-4, "rests on y = 0: {}", bottom(o));
    assert!(
        e.take_effects()
            .iter()
            .all(|f| !matches!(f, Effect::Note(_)))
    );
    e.undo();
    assert_eq!(scene(&e).objects.len(), n, "one undo step");
    // Lines only: refused, nothing added.
    let lines = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><path d="M1 1 L9 9" stroke="black" fill="none"/></svg>"#;
    assert_eq!(
        e.add_logo("lines.svg", lines),
        Err("That SVG has no filled shapes to make solid.".into())
    );
    assert_eq!(scene(&e).objects.len(), n);
    assert_eq!(
        e.add_logo("junk.svg", b"not an svg"),
        Err("Saf3D can't open that SVG.".into())
    );
    // Lines beside shapes: added, with a note.
    let both = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect x="1" y="1" width="8" height="4"/><path d="M1 8 L9 8" stroke="black" fill="none"/></svg>"#;
    assert_eq!(e.add_logo("both.svg", both), Ok(()));
    assert_eq!(scene(&e).objects.len(), n + 1);
    assert!(e.take_effects().contains(&Effect::Note(
        "Lines in the SVG are left out; only filled shapes are made solid.".into()
    )));
}

#[test]
fn add_kept_picture_is_one_step() {
    use crate::editor::text_edit::keep_picture;
    assets::test_dir();
    let (mut e, _d) = open();
    let n = scene(&e).objects.len();
    let png = crate::io::png::encode_png(4, 2, &[90u8; 4 * 2 * 4]);
    // The picker's thread: decoded, capped and kept.
    let (asset, aspect) = keep_picture(&png).unwrap();
    assert!((aspect - 2.0).abs() < 1e-6);
    assert!(assets::path(&asset).is_some());
    assert_eq!(
        keep_picture(b"not a picture"),
        Err("Saf3D can't open that picture.".into())
    );
    // The window thread only adds it.
    e.add_kept_picture("wide.png", asset.clone(), aspect);
    let o = scene(&e).objects.last().unwrap();
    assert_eq!(o.name, "wide");
    assert_eq!(e.selected, Some(o.id));
    assert_eq!(
        o.kind,
        ObjectKind::Picture(crate::scene::PictureSpec { asset, aspect })
    );
    assert_eq!(o.material.gloss, 0.0);
    assert!(bottom(o).abs() < 1e-4, "rests on y = 0: {}", bottom(o));
    e.undo();
    assert_eq!(scene(&e).objects.len(), n, "one undo step");
}

#[test]
fn add_picture() {
    assets::test_dir();
    let (mut e, _d) = open();
    let n = scene(&e).objects.len();
    let png = crate::io::png::encode_png(3, 2, &[200u8; 3 * 2 * 4]);
    assert_eq!(e.add_picture("photo.png", &png), Ok(()));
    let o = scene(&e).objects.last().unwrap();
    assert_eq!(o.name, "photo");
    assert_eq!(e.selected, Some(o.id));
    let ObjectKind::Picture(p) = &o.kind else {
        panic!("{:?}", o.kind)
    };
    assert!((p.aspect - 1.5).abs() < 1e-6);
    assert!(p.asset.ends_with(".png"));
    assert!(assets::path(&p.asset).is_some());
    assert_eq!(o.material, crate::scene::Material::default());
    assert_eq!(o.material.gloss, 0.0);
    assert!(bottom(o).abs() < 1e-4, "rests on y = 0: {}", bottom(o));
    e.undo();
    assert_eq!(scene(&e).objects.len(), n, "one undo step");
    assert_eq!(
        e.add_picture("x.png", b"not a picture"),
        Err("Saf3D can't open that picture.".into())
    );
    assert_eq!(scene(&e).objects.len(), n);
}

#[test]
fn export_effects() {
    let (mut e, _d) = open();
    let fx = click(&mut e, Target::SceneMenu(SceneAction::ExportModel));
    assert!(
        fx.contains(&Effect::PickExport {
            name: "Untitled scene.glb".into(),
            only: None
        }),
        "{fx:?}"
    );
    let id = sphere(&e);
    let fx = click(&mut e, Target::ObjectMenu(id, ObjectAction::Export));
    assert!(
        fx.contains(&Effect::PickExport {
            name: "Sphere.glb".into(),
            only: Some(id)
        }),
        "{fx:?}"
    );
    // Not for the endless ground.
    let g = ground(&e);
    let fx = click(&mut e, Target::ObjectMenu(g, ObjectAction::Export));
    assert!(fx.iter().all(|f| !matches!(f, Effect::PickExport { .. })));
    // A group (an imported model, say) exports whole.
    let (grp, _) = grouped(&mut e);
    let fx = click(&mut e, Target::ObjectMenu(grp, ObjectAction::Export));
    assert!(
        fx.contains(&Effect::PickExport {
            name: "Group.glb".into(),
            only: Some(grp)
        }),
        "{fx:?}"
    );
}

#[test]
fn object_menus_by_kind() {
    let (e, _d) = open();
    let s = scene(&e);
    let labels = |kind: &ObjectKind, many| -> Vec<&str> {
        ObjectAction::menu(kind, many)
            .into_iter()
            .map(|a| a.label(true))
            .collect()
    };
    let sphere = &s.get(sphere(&e)).unwrap().kind;
    assert_eq!(
        labels(sphere, false),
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
    assert_eq!(
        labels(&s.get(ground(&e)).unwrap().kind, false),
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
    let light = ObjectKind::Light(crate::scene::Lamp::point([1.0; 3], 1.0, 5.0));
    assert_eq!(
        labels(&light, false),
        ["Duplicate", "Rename", "Hide", "Delete"]
    );
    // Two or more selected: Group. A group: Ungroup, and no material.
    assert_eq!(
        labels(&light, true),
        ["Duplicate", "Group", "Rename", "Hide", "Delete"]
    );
    assert_eq!(
        labels(&ObjectKind::Group, false),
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
}

#[test]
fn open_scene_with_missing_asset_notes() {
    assets::test_dir();
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().to_path_buf());
    let id = store.create();
    let mut s = crate::scene::new_scene();
    let gold = crate::scene::presets::preset("Gold").unwrap();
    s.add(
        ObjectKind::Picture(PictureSpec {
            asset: "00000000000000ff-9.png".into(),
            aspect: 1.0,
        }),
        Default::default(),
        gold.clone(),
    );
    for _ in 0..2 {
        s.add(
            ObjectKind::Text(TextSpec {
                font: "No Such Family Here".into(),
                ..Default::default()
            }),
            Default::default(),
            gold.clone(),
        );
    }
    store.save(&id, &s, None).unwrap();
    let mut e = Editor::new(Store::new(dir.path().to_path_buf()));
    e.open_kept(id).unwrap();
    let notes: Vec<_> = e
        .take_effects()
        .into_iter()
        .filter_map(|f| match f {
            Effect::Note(n) => Some(n),
            _ => None,
        })
        .collect();
    let fallback = crate::geom::outline::resolve_family("").0;
    let want = format!(
        "A picture, logo or model this scene uses is missing. \
         The font \"No Such Family Here\" isn't installed; using {fallback}."
    );
    assert_eq!(
        notes,
        std::slice::from_ref(&want),
        "one note, so none is hidden"
    );
    assert_eq!(e.note.as_ref().map(|n| n.0.as_str()), Some(want.as_str()));
    // A scene with neither says nothing.
    let (mut e2, d2) = ed();
    let store = Store::new(d2.path().to_path_buf());
    let id = store.create();
    store.save(&id, &crate::scene::new_scene(), None).unwrap();
    e2.open_kept(id).unwrap();
    assert!(e2.take_effects().is_empty());
}

#[test]
fn frame_fits_the_real_bounds() {
    let (mut e, _d) = open();
    let id = add_text(&mut e);
    let at = Vec3::new(4.0, 2.0, -3.0);
    {
        let o = e.scene.as_mut().unwrap().get_mut(id).unwrap();
        o.at.pos = at;
        o.kind = ObjectKind::Text(TextSpec {
            text: "WWWWWWWWWWWW".into(),
            ..Default::default()
        });
    }
    e.on(key('f', false, false), None);
    let wide = e.view.dist;
    assert!((e.view.target - at).length() < 0.2, "{:?}", e.view.target);
    // A one-letter text frames much closer.
    if let ObjectKind::Text(t) = &mut e.scene.as_mut().unwrap().get_mut(id).unwrap().kind {
        t.text = "W".into();
    }
    e.on(key('f', false, false), None);
    assert!(wide > 4.0 * e.view.dist, "{wide} vs {}", e.view.dist);
}

#[test]
fn typing_is_kept_only_when_done() {
    let (mut e, _d) = open();
    let id = add_text(&mut e);
    e.due_save(true);
    press(&mut e, Control::TextEdit);
    e.on(Input::Text("New".into()), None);
    assert!(e.due_save(false).is_none(), "not while typing");
    for _ in 0..3 {
        e.on(plain(Key::Backspace), None);
    }
    assert_eq!(spec(&e, id).text, "", "emptied, shown live");
    // Closing forces a save: the typing finishes, and empty keeps the old text.
    let job = e.due_save(true).expect("a save");
    let ObjectKind::Text(t) = &job.scene.get(id).unwrap().kind else {
        panic!()
    };
    assert_eq!(t.text, "Text");
    assert!(e.typing.is_none());
    // A typed text is committed and kept.
    press(&mut e, Control::TextEdit);
    e.on(Input::Text("Kept".into()), None);
    let job = e.due_save(true).expect("a save");
    let ObjectKind::Text(t) = &job.scene.get(id).unwrap().kind else {
        panic!()
    };
    assert_eq!(t.text, "Kept");
    e.undo();
    assert_eq!(spec(&e, id).text, "Text", "its own undo step");
}

#[test]
fn adding_a_logo_ends_the_typing_first() {
    assets::test_dir();
    let (mut e, _d) = open();
    let id = add_text(&mut e);
    press(&mut e, Control::TextEdit);
    e.on(Input::Text("Typed".into()), None);
    e.families = vec!["Inter".into()];
    assert_eq!(e.add_logo("star.svg", SQUARE_SVG), Ok(()));
    assert!(e.typing.is_none() && e.font_search.is_none());
    let n = scene(&e).objects.len();
    e.undo();
    assert_eq!(
        scene(&e).objects.len(),
        n - 1,
        "the first undo takes the logo"
    );
    assert_eq!(spec(&e, id).text, "Typed", "and only the logo");
    e.undo();
    assert_eq!(spec(&e, id).text, "Text");
}

#[test]
fn sideways_scroll_leaves_the_font_list() {
    let (mut e, _d) = open();
    add_text(&mut e);
    e.families = (0..30).map(|i| format!("F{i}")).collect();
    press(&mut e, Control::Font);
    let first = e.font_search.as_ref().unwrap().first;
    e.on(
        Input::Scroll {
            at: (0.0, 0.0),
            delta: (5.0, 0.0),
            pixels: true,
            mods: Mods::default(),
        },
        Some(Target::FontPick(0)),
    );
    assert_eq!(e.font_search.as_ref().unwrap().first, first);
}

#[test]
fn live_terrain_none_without_stroke() {
    let (mut e, _d) = open();
    assert!(e.live_terrain().is_none());
    // A terrain in the scene, even selected, isn't live until stroked.
    let s = e.scene.as_mut().unwrap();
    let id = s.add(
        ObjectKind::Terrain(crate::scene::TerrainSpec::new("none.png".into(), 128)),
        crate::scene::Transform::default(),
        crate::scene::Material::default(),
    );
    e.selected = Some(id);
    assert!(e.live_terrain().is_none());
    // A stroke under way gives its object and grid.
    crate::io::assets::test_dir();
    let name = crate::terrain::keep(&crate::terrain::Heights::flat(4, 0.5)).unwrap();
    if let Some(ObjectKind::Terrain(t)) = e.scene.as_mut().unwrap().get_mut(id).map(|o| &mut o.kind)
    {
        (t.heights, t.res) = (name, 4);
    }
    assert!(e.begin_stroke(id));
    let (lid, h) = e.live_terrain().unwrap();
    assert_eq!((lid, h.res), (id, 4));
    e.cancel_stroke();
    assert!(e.live_terrain().is_none());
}

// ---- Terrains (stage 3) ---------------------------------------------------------

use crate::scene::{Brush, Pattern, Style, TerrainSpec};
use crate::terrain::{self, Heights};

/// A terrain over `h`, kept, at `at`: selected, with the Terrain tool.
fn put_terrain(e: &mut Editor, h: &Heights, at: Transform) -> u64 {
    assets::test_dir();
    let name = terrain::keep(h).unwrap();
    let id = e.scene.as_mut().unwrap().add(
        ObjectKind::Terrain(TerrainSpec::new(name, h.res)),
        at,
        Material::default(),
    );
    e.selected = Some(id);
    e.set_tool(Some(Tool::Terrain));
    id
}

/// Adds a terrain from the Add pill and picks the Terrain tool.
fn add_terrain(e: &mut Editor) -> u64 {
    assets::test_dir();
    click(e, Target::Add(AddItem::Terrain));
    e.set_tool(Some(Tool::Terrain));
    e.selected.unwrap()
}

fn tspec(e: &Editor, id: u64) -> &TerrainSpec {
    match &obj(e, id).kind {
        ObjectKind::Terrain(t) => t,
        k => panic!("{k:?} isn't a terrain"),
    }
}

/// Where object point `p` of `id` shows on screen.
fn on_terrain(e: &Editor, id: u64, p: Vec3) -> (f32, f32) {
    scr(e, obj(e, id).at.matrix().transform_point3(p))
}

/// Makes the stroke's last step `secs` older (pointer time passing).
fn age_stroke(e: &mut Editor, secs: f32) {
    let Gesture::Stroke(st) = &mut e.gesture else {
        panic!("no stroke under way");
    };
    st.last -= Duration::from_secs_f32(secs);
}

/// How many kept heights are `res` a side.
fn kept_of_res(res: u32) -> usize {
    std::fs::read_dir(assets::dir()).map_or(0, |rd| {
        rd.flatten()
            .filter(|f| {
                std::fs::read(f.path())
                    .ok()
                    .and_then(|b| Heights::from_png16(&b))
                    .is_some_and(|h| h.res == res)
            })
            .count()
    })
}

fn max_diff(a: &Heights, b: &Heights) -> f32 {
    assert_eq!(a.res, b.res);
    a.h.iter()
        .zip(&b.h)
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, f32::max)
}

#[test]
fn t_key_picks_terrain_tool() {
    let (mut e, _d) = open();
    e.on(key('t', false, false), None);
    assert_eq!(e.tool, Some(Tool::Terrain));
    assert!(e.tool_open);
    assert_eq!(
        shortcut(&Key::Char('t'), Mods::default()),
        Some(Command::Tool(Tool::Terrain))
    );
}

#[test]
fn add_terrain_defaults() {
    let (mut e, _d) = open();
    let n = scene(&e).objects.len();
    let undo = e.undo.len();
    let id = add_terrain(&mut e);
    assert_eq!(scene(&e).objects.len(), n + 1);
    assert_eq!(e.undo.len(), undo + 1, "one undo step");
    let o = obj(&e, id);
    assert_eq!(o.name, "Terrain");
    let t = tspec(&e, id);
    assert_eq!(*t, TerrainSpec::new(t.heights.clone(), 256));
    assert_eq!(
        (t.style, t.roughness, t.seed),
        (Style::Mountains, 0.5, 1),
        "generated with the defaults"
    );
    assert_eq!(
        (t.brush, t.brush_size, t.strength, t.erosion),
        (Brush::Raise, 0.15, 0.5, 0.5)
    );
    assert_eq!(o.at.size, Vec3::new(10.0, 2.5, 10.0));
    assert_eq!(o.at.turn, Vec3::ZERO);
    assert!((o.at.pos.y - 0.01).abs() < 1e-6, "rests 0.01 above y = 0");
    // Kept, and the load cache holds just what's on disk.
    let h = terrain::load(&t.heights).unwrap();
    let disk =
        Heights::from_png16(&std::fs::read(assets::path(&t.heights).unwrap()).unwrap()).unwrap();
    assert_eq!(*h, disk);
    let made = terrain::generate::generate(Style::Mountains, 256, 0.5, 1);
    assert!(max_diff(&h, &made) < 1e-4);
    e.undo();
    assert_eq!(scene(&e).objects.len(), n);
}

#[test]
fn stroke_is_one_undo_step_and_one_asset() {
    let (mut e, _d) = open();
    let at = Transform {
        size: Vec3::new(4.0, 1.0, 4.0),
        ..Transform::default()
    };
    // 37 a side: no other test keeps heights this size.
    let id = put_terrain(&mut e, &Heights::flat(37, 0.2), at);
    let (undo0, asset0, kept0) = (e.undo.len(), tspec(&e, id).heights.clone(), kept_of_res(37));
    let p = on_terrain(&e, id, Vec3::new(0.0, 0.2, 0.0));
    e.on(down(p), None);
    assert!(e.busy());
    let live = |e: &Editor| e.live_terrain().map(|(i, h)| (i, h.clone()));
    let (lid, h1) = live(&e).expect("a stroke under way");
    assert_eq!(lid, id);
    assert!(h1.sample(0.0, 0.0) > 0.2, "the press dabs");
    for k in 0..4 {
        age_stroke(&mut e, 0.05);
        e.on(
            Input::Move {
                at: (p.0 + k as f32, p.1),
            },
            None,
        );
    }
    let h2 = live(&e).unwrap().1;
    assert!(h2.sample(0.0, 0.0) > h1.sample(0.0, 0.0) + 0.02, "it rises");
    assert_eq!(tspec(&e, id).heights, asset0, "nothing kept mid-stroke");
    assert_eq!(e.undo.len(), undo0);
    assert_eq!(kept_of_res(37), kept0);
    up(&mut e, p);
    assert!(!e.busy() && e.live_terrain().is_none());
    let asset1 = tspec(&e, id).heights.clone();
    assert_ne!(asset1, asset0);
    assert!(max_diff(&terrain::load(&asset1).unwrap(), &h2) < 1e-4);
    assert_eq!(e.undo.len(), undo0 + 1, "one undo step");
    assert_eq!(kept_of_res(37), kept0 + 1, "one asset for the stroke");
    e.undo();
    assert_eq!(tspec(&e, id).heights, asset0);
    e.redo();
    assert_eq!(tspec(&e, id).heights, asset1);
    // Esc mid-stroke puts the heights back.
    e.on(down(p), None);
    age_stroke(&mut e, 0.05);
    e.on(Input::Move { at: p }, None);
    assert!(e.live_terrain().is_some());
    e.on(esc(), None);
    assert!(e.live_terrain().is_none() && !e.busy());
    assert_eq!(e.tool, Some(Tool::Terrain), "Esc only stopped the stroke");
    up(&mut e, p);
    assert_eq!(tspec(&e, id).heights, asset1);
    assert_eq!(e.undo.len(), undo0 + 1);
    assert_eq!(kept_of_res(37), kept0 + 1);
    // A press that misses the terrain orbits.
    let yaw = e.view.yaw;
    e.on(down((400.0, 40.0)), None);
    e.on(Input::Move { at: (440.0, 40.0) }, None);
    up(&mut e, (440.0, 40.0));
    assert_ne!(e.view.yaw, yaw);
    assert_eq!(tspec(&e, id).heights, asset1);
    assert_eq!(e.selected, Some(id));
}

#[test]
fn stroke_on_turned_terrain_hits_under_pointer() {
    let (mut e, _d) = open();
    let at = Transform {
        pos: Vec3::new(0.5, 0.0, -0.5),
        turn: Vec3::new(10.0, 90.0, 0.0),
        size: Vec3::new(3.0, 1.0, 5.0),
    };
    let id = put_terrain(&mut e, &Heights::flat(64, 0.5), at);
    let target = (0.4, -0.3);
    let p = on_terrain(&e, id, Vec3::new(target.0, 0.5, target.1));
    e.on(down(p), None);
    up(&mut e, p);
    let h = terrain::load(&tspec(&e, id).heights).unwrap();
    let (mut best, mut cell) = (0.0, (0, 0));
    for j in 0..h.res {
        for i in 0..h.res {
            if h.at(i, j) - 0.5 > best {
                (best, cell) = (h.at(i, j) - 0.5, (i, j));
            }
        }
    }
    assert!(best > 0.0, "the press raised it");
    let n = (h.res - 1) as f32;
    let (x, z) = (
        -1.0 + 2.0 * cell.0 as f32 / n,
        -1.0 + 2.0 * cell.1 as f32 / n,
    );
    assert!(
        (x - target.0).abs() < 0.05 && (z - target.1).abs() < 0.05,
        "rose most at {x}, {z}, not under the pointer"
    );
}

#[test]
fn a_press_on_another_terrain_selects_it() {
    let (mut e, _d) = open();
    let at = Transform {
        size: Vec3::new(4.0, 1.0, 4.0),
        ..Transform::default()
    };
    let id = put_terrain(&mut e, &Heights::flat(16, 0.3), at);
    e.selected = None;
    let p = on_terrain(&e, id, Vec3::new(0.0, 0.3, 0.0));
    e.on(down(p), None);
    up(&mut e, p);
    assert_eq!(e.selected, Some(id));
    assert_eq!(e.undo.len(), 0, "selecting isn't sculpting");
}

#[test]
fn lattice_toggle_undo() {
    let (mut e, _d) = open();
    let id = add_terrain(&mut e);
    assert!(!tspec(&e, id).symmetric);
    let n = e.undo.len();
    press(&mut e, Control::Lattice(true));
    assert!(tspec(&e, id).symmetric);
    assert_eq!(e.undo.len(), n + 1);
    press(&mut e, Control::Lattice(true));
    assert_eq!(e.undo.len(), n + 1, "already on does nothing");
    // The bounds reach below y = 0, and a ray from below meets the same cell.
    let kind = e.scene.as_ref().unwrap().get(id).unwrap().kind.clone();
    let (lo, hi) = terrain_edit::terrain_bounds(&kind).unwrap();
    assert_eq!(lo.y, -hi.y);
    let h = Heights::flat(16, 0.5);
    let mk = |from: f32| crate::trace::Ray {
        o: Vec3::new(0.3, from, -0.2),
        d: Vec3::new(0.0, -from.signum(), 0.0),
    };
    let up = terrain_edit::ray_terrain(&h, &Mat4::IDENTITY, &mk(2.0), true).unwrap();
    let down = terrain_edit::ray_terrain(&h, &Mat4::IDENTITY, &mk(-2.0), true).unwrap();
    assert!((up.0 - down.0).length() < 1e-4 && (up.1 - down.1).abs() < 1e-3);
    e.undo();
    assert!(!tspec(&e, id).symmetric);
    e.redo();
    assert!(tspec(&e, id).symmetric);
}

#[test]
fn make_new_and_resolution_are_one_step_each() {
    let (mut e, _d) = open();
    let id = add_terrain(&mut e);
    let a0 = tspec(&e, id).heights.clone();
    press(&mut e, Control::TerrainStyle(Style::Hills));
    assert_eq!(tspec(&e, id).style, Style::Hills);
    assert_eq!(tspec(&e, id).heights, a0, "a style alone doesn't remake");
    let n = e.undo.len();
    press(&mut e, Control::MakeNew);
    let a1 = tspec(&e, id).heights.clone();
    assert_ne!(a1, a0);
    let made = terrain::generate::generate(Style::Hills, 256, 0.5, 1);
    assert!(max_diff(&terrain::load(&a1).unwrap(), &made) < 1e-4);
    assert_eq!(e.undo.len(), n + 1);
    press(&mut e, Control::TerrainRes(128));
    let t = tspec(&e, id);
    assert_eq!(t.res, 128);
    let h = terrain::load(&t.heights).unwrap();
    assert_eq!(h.res, 128);
    assert!((h.sample(0.3, -0.2) - made.sample(0.3, -0.2)).abs() < 0.02);
    assert_eq!(e.undo.len(), n + 2);
    press(&mut e, Control::TerrainRes(128));
    assert_eq!(e.undo.len(), n + 2, "the same resolution does nothing");
    e.undo();
    assert_eq!(
        (tspec(&e, id).res, tspec(&e, id).heights.clone()),
        (256, a1)
    );
    e.undo();
    assert_eq!(tspec(&e, id).heights, a0);
}

#[test]
fn stale_erosion_is_dropped() {
    let (mut e, _d) = open();
    let id = add_terrain(&mut e);
    let a0 = tspec(&e, id).heights.clone();
    let sc = e.id.clone().unwrap();
    let fx = press(&mut e, Control::WaterErode);
    assert_eq!(
        fx,
        [Effect::Erode {
            scene: sc.clone(),
            id,
            from: a0.clone(),
            kind: ErodeKind::Water,
            amount: 0.5,
            seed: 1,
        }]
    );
    // It failed: its note shows, and the terrain can erode again.
    e.apply_erosion(&sc, id, &a0, Err("no".into()));
    assert_eq!(e.take_effects(), [Effect::Note("no".into())]);
    assert_eq!(tspec(&e, id).heights, a0);
    e.set_number(Control::ErosionAmount, 0.8);
    let fx = press(&mut e, Control::ThermalErode);
    assert!(
        matches!(&fx[..], [Effect::Erode { kind: ErodeKind::Thermal, amount, .. }] if (*amount - 0.8).abs() < 1e-6),
        "{fx:?}"
    );
    // Remade (new seed) while the erosion ran.
    e.set_number(Control::Seed, 7.0);
    press(&mut e, Control::MakeNew);
    let a1 = tspec(&e, id).heights.clone();
    assert_ne!(a1, a0);
    let n = e.undo.len();
    let mut h = (*terrain::load(&a0).unwrap()).clone();
    terrain::erode::thermal(&mut h, 0.5);
    let r = terrain::keep(&h).unwrap();
    e.apply_erosion(&sc, id, &a0, Ok(r.clone()));
    assert_eq!(tspec(&e, id).heights, a1, "made from old heights: dropped");
    e.apply_erosion(&sc, id + 99, &a1, Ok(r.clone()));
    assert_eq!(
        (tspec(&e, id).heights.clone(), e.undo.len()),
        (a1.clone(), n)
    );
    e.apply_erosion(&sc, id, &a1, Ok(r.clone()));
    assert_eq!(tspec(&e, id).heights, r);
    assert_eq!(e.undo.len(), n + 1);
    e.undo();
    assert_eq!(tspec(&e, id).heights, a1);
}

#[test]
fn heightmap_import_asks_then_replaces_the_heights() {
    let (mut e, _d) = open();
    let id = add_terrain(&mut e);
    let fx = press(&mut e, Control::ImportHeightmap);
    assert_eq!(fx, [Effect::PickOpen(OpenFor::Heightmap)]);
    assert_eq!(e.selected_terrain().map(|(i, _)| i), Some(id));
    let a0 = tspec(&e, id).heights.clone();
    let n = e.undo.len();
    let asset = terrain::keep(&Heights::flat(128, 0.25)).unwrap();
    e.add_heightmap(&e.id.clone().unwrap(), id, asset.clone());
    assert_eq!(
        (tspec(&e, id).heights.clone(), tspec(&e, id).res),
        (asset, 128)
    );
    assert_eq!(e.undo.len(), n + 1);
    e.undo();
    assert_eq!(
        (tspec(&e, id).heights.clone(), tspec(&e, id).res),
        (a0, 256)
    );
}

#[test]
fn terrain_numbers_and_chips_hold_their_limits() {
    let (mut e, _d) = open();
    let id = add_terrain(&mut e);
    for (c, typed, want) in [
        (Control::BrushSize, 5.0, 1.0),
        (Control::BrushSize, 0.0, 0.01),
        (Control::BrushStrength, 0.0, 0.01),
        (Control::BrushStrength, 0.4, 0.4),
        (Control::Roughness, 2.0, 1.0),
        (Control::Roughness, -1.0, 0.0),
        (Control::Seed, 12345.0, 9999.0),
        (Control::Seed, 3.6, 4.0),
        (Control::ErosionAmount, 0.0, 0.05),
        (Control::CliffSlope, 90.0, 85.0),
        (Control::CliffSlope, 1.0, 5.0),
        (Control::SnowLine, 1.5, 1.0),
        (Control::SnowLine, 0.6, 0.6),
    ] {
        e.set_number(c, typed);
        let got = e.number(c).unwrap();
        assert!((got - want).abs() < 1e-5, "{c:?} {typed} gave {got}");
    }
    let t = tspec(&e, id);
    assert_eq!(t.seed, 4);
    assert!((t.look.cliff_slope - 5.0).abs() < 1e-6 && (t.look.snow_line - 0.6).abs() < 1e-6);
    press(&mut e, Control::TerrainBrush(Brush::Flatten));
    assert_eq!(tspec(&e, id).brush, Brush::Flatten);
    // Not a terrain: no terrain numbers.
    e.selected = Some(sphere(&e));
    assert_eq!(e.number(Control::BrushSize), None);
}

#[test]
fn look_rows_edit_band_materials() {
    let (mut e, _d) = open();
    let id = add_terrain(&mut e);
    let before = obj(&e, id).clone();
    let ObjectKind::Terrain(t0) = &before.kind else {
        unreachable!()
    };
    let at = |name: &str| {
        crate::scene::presets::builtin_presets()
            .iter()
            .position(|p| p.name == name)
            .unwrap()
    };
    press(&mut e, Control::Look(MaterialFor::Cliffs));
    assert!(e.material_open && e.tool_open);
    assert_eq!(e.material_for, MaterialFor::Cliffs);
    press(&mut e, Control::Preset(at("Gold")));
    let t = tspec(&e, id);
    assert_eq!(t.look.cliffs.name, "Gold");
    assert_eq!(
        (&t.look.flats, &t.look.peaks),
        (&t0.look.flats, &t0.look.peaks)
    );
    assert_eq!(
        obj(&e, id).material,
        before.material,
        "not the object's own"
    );
    e.set_number(Control::Gloss, 10.0);
    assert!((tspec(&e, id).look.cliffs.gloss - 0.1).abs() < 1e-6);
    assert_eq!(
        e.colour_of(ColourFor::Surface),
        Some(colour::to_srgb8(tspec(&e, id).look.cliffs.colour))
    );
    // Esc goes back to the terrain pill.
    e.on(esc(), None);
    assert!(!e.material_open && e.tool == Some(Tool::Terrain));
    press(&mut e, Control::Look(MaterialFor::Peaks));
    press(&mut e, Control::Pattern(Pattern::Marble));
    assert_eq!(tspec(&e, id).look.peaks.pattern, Pattern::Marble);
    assert_eq!(tspec(&e, id).look.cliffs.name, "Gold");
    // Edit material on a terrain edits its flats.
    click(&mut e, Target::ObjectMenu(id, ObjectAction::EditMaterial));
    press(&mut e, Control::Preset(at("Glass")));
    assert_eq!(tspec(&e, id).look.flats.name, "Glass");
    // A sphere's material pill still edits the sphere.
    let s = sphere(&e);
    click(&mut e, Target::ObjectMenu(s, ObjectAction::EditMaterial));
    assert_eq!(e.material_for, MaterialFor::Object);
    press(&mut e, Control::Preset(at("Gold")));
    assert_eq!(obj(&e, s).material.name, "Gold");
    assert_eq!(tspec(&e, id).look.flats.name, "Glass");
}

#[test]
fn brush_circle_follows_the_pointer_over_the_terrain() {
    let (mut e, _d) = open();
    let at = Transform {
        size: Vec3::new(4.0, 1.0, 4.0),
        ..Transform::default()
    };
    let id = put_terrain(&mut e, &Heights::flat(32, 0.2), at);
    let p = on_terrain(&e, id, Vec3::new(0.1, 0.2, 0.2));
    e.on(Input::Move { at: p }, None);
    let g = e.gizmo();
    assert_eq!(g.len(), 1);
    let (h, pts) = &g[0];
    assert_eq!(*h, gizmo::Handle::Brush);
    assert!(pts.len() > 16);
    let n = pts.len() as f32;
    let c = pts
        .iter()
        .fold((0.0, 0.0), |a, q| (a.0 + q.0 / n, a.1 + q.1 / n));
    assert!((c.0 - p.0).hypot(c.1 - p.1) < 25.0, "{c:?} round {p:?}");
    assert_eq!(e.hot_handle(), None);
    // Off the terrain: no circle.
    e.on(Input::Move { at: (400.0, 40.0) }, None);
    assert!(e.gizmo().is_empty());
    // Other tools as before.
    e.on(Input::Move { at: p }, None);
    e.set_tool(Some(Tool::Select));
    assert!(e.gizmo().iter().all(|(h, _)| *h != gizmo::Handle::Brush));
}

#[test]
fn missing_terrain_has_its_own_note() {
    assets::test_dir();
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().to_path_buf());
    let id = store.create();
    let mut s = crate::scene::new_scene();
    s.add(
        ObjectKind::Terrain(TerrainSpec::new("00000000000000ee-9.png".into(), 256)),
        Default::default(),
        Material::default(),
    );
    store.save(&id, &s, None).unwrap();
    let mut e = Editor::new(Store::new(dir.path().to_path_buf()));
    e.open_kept(id).unwrap();
    assert_eq!(
        e.note.as_ref().map(|n| n.0.as_str()),
        Some("A terrain this scene uses is missing.")
    );
}

#[test]
#[ignore = "release timing"]
fn terrain_edits_512_speed() {
    let (mut e, _d) = open();
    let id = add_terrain(&mut e);
    let t = Instant::now();
    press(&mut e, Control::TerrainRes(512));
    println!("resolution to 512 (resample + keep): {:?}", t.elapsed());
    let t = Instant::now();
    press(&mut e, Control::MakeNew);
    let ms = t.elapsed().as_millis();
    println!("Make new 512 (generate + keep): {ms} ms");
    assert!(ms <= 150, "{ms} ms");
    let p = on_terrain(&e, id, Vec3::new(0.0, 0.6, 0.0));
    e.on(Input::Move { at: p }, None);
    let t = Instant::now();
    for _ in 0..100 {
        assert!(!e.gizmo().is_empty());
    }
    println!("brush circle: {:?} a frame", t.elapsed() / 100);
    e.on(down(p), None);
    let t = Instant::now();
    for k in 0..100 {
        age_stroke(&mut e, 0.016);
        e.on(
            Input::Move {
                at: (p.0 + (k % 10) as f32, p.1),
            },
            None,
        );
    }
    println!("stroke step: {:?}", t.elapsed() / 100);
    let t = Instant::now();
    up(&mut e, p);
    println!("stroke end (keep): {:?}", t.elapsed());
}

#[test]
fn erosion_or_heightmap_during_a_stroke_is_dropped() {
    let (mut e, _d) = open();
    let at = Transform {
        size: Vec3::new(4.0, 1.0, 4.0),
        ..Transform::default()
    };
    let id = put_terrain(&mut e, &Heights::flat(24, 0.2), at);
    let (from, undo0) = (tspec(&e, id).heights.clone(), e.undo.len());
    let eroded = terrain::keep(&Heights::flat(24, 0.1)).unwrap();
    let imported = terrain::keep(&Heights::flat(24, 0.05)).unwrap();
    let p = on_terrain(&e, id, Vec3::new(0.0, 0.2, 0.0));
    e.on(down(p), None);
    let live = e.live_terrain().unwrap().1.clone();
    let sc = e.id.clone().unwrap();
    e.apply_erosion(&sc, id, &from, Ok(eroded));
    e.add_heightmap(&sc, id, imported);
    assert_eq!(tspec(&e, id).heights, from, "nothing lands mid-stroke");
    up(&mut e, p);
    let kept = terrain::load(&tspec(&e, id).heights).unwrap();
    assert!(max_diff(&kept, &live) < 1e-4, "the stroke's heights");
    assert_eq!(e.undo.len(), undo0 + 1);
}

#[test]
fn a_second_button_mid_stroke_keeps_the_stroke() {
    let (mut e, _d) = open();
    let at = Transform {
        size: Vec3::new(4.0, 1.0, 4.0),
        ..Transform::default()
    };
    let id = put_terrain(&mut e, &Heights::flat(24, 0.2), at);
    let p = on_terrain(&e, id, Vec3::new(0.0, 0.2, 0.0));
    for (k, b) in [Button::Middle, Button::Secondary].into_iter().enumerate() {
        let before = tspec(&e, id).heights.clone();
        e.on(down(p), None);
        assert!(e.live_terrain().is_some());
        e.on(
            Input::Down {
                at: p,
                button: b,
                mods: Mods::default(),
            },
            None,
        );
        assert!(e.live_terrain().is_none(), "{b:?}");
        assert_ne!(tspec(&e, id).heights, before, "{b:?} kept the stroke");
        assert_eq!(e.undo.len(), k + 1);
        up(&mut e, p);
    }
}

/// Picking a terrain marches its heights (R40): no mesh or BVH is built
/// on the window thread, even right after a stroke made new heights. F
/// frames it without one too.
#[test]
fn picking_or_framing_a_terrain_builds_no_mesh() {
    let (mut e, _d) = open();
    let at = Transform {
        size: Vec3::new(4.0, 1.0, 4.0),
        ..Transform::default()
    };
    // 43 a side: no other test keeps heights this size.
    let id = put_terrain(&mut e, &Heights::flat(43, 0.2), at.clone());
    let p = on_terrain(&e, id, Vec3::new(0.6, 0.2, 0.6));
    e.on(down(p), None);
    up(&mut e, p);
    let kind = obj(&e, id).kind.clone();
    assert!(!crate::geom::is_cached(&kind), "the stroke built no mesh");
    e.set_tool(Some(Tool::Select));
    e.selected = None;
    e.on(down(p), None);
    up(&mut e, p);
    assert_eq!(e.selected, Some(id), "the click picks the terrain");
    assert!(!crate::geom::is_cached(&kind), "picking built no mesh");
    // F frames it round its box: x, z in [-1, 1], y in [0, max height].
    e.on(key('f', false, false), None);
    assert!(!crate::geom::is_cached(&kind), "framing built no mesh");
    let top = terrain::load(&tspec(&e, id).heights)
        .unwrap()
        .h
        .iter()
        .fold(0.0f32, |a, b| a.max(*b));
    let centre = at.matrix().transform_point3(Vec3::new(0.0, top / 2.0, 0.0));
    assert!(
        (e.view.target - centre).length() < 1e-3,
        "{} vs {centre}",
        e.view.target
    );
}

/// R43: a new terrain's near edge sits where a new object would go (the
/// view's centre ray on the ground), and it reaches away from the view.
#[test]
fn a_new_terrain_reaches_away_from_the_view() {
    for yaw in [0.0, 30.0, -120.0] {
        let (mut e, _d) = open();
        e.view.yaw = yaw;
        let ray = e.view.ray_at((WIN.0 / 2.0, WIN.1 / 2.0), WIN);
        let g = ray.at(-ray.o.y / ray.d.y);
        let id = add_terrain(&mut e);
        let at = &obj(&e, id).at;
        assert_eq!(at.size, Vec3::new(10.0, 2.5, 10.0), "size kept (R41)");
        assert!((at.pos.y - 0.01).abs() < 1e-6, "lift kept (R39)");
        let off = glam::Vec2::new(at.pos.x - g.x, at.pos.z - g.z);
        // The ground point is on the terrain's edge…
        let edge = off.x.abs().max(off.y.abs());
        assert!((edge - 10.0).abs() < 1e-3, "yaw {yaw}: {off}");
        // …the nearest to the view: the terrain lies beyond it.
        let ahead = glam::Vec2::new(ray.d.x, ray.d.z).normalize();
        assert!(
            (off.normalize() - ahead).length() < 1e-3,
            "yaw {yaw}: {off} not along {ahead}"
        );
    }
}

/// Undo can't bring back heights another drop's sweep took: opening a
/// scene makes the assets it names young, and each save makes the ones
/// its undo steps name young.
#[test]
fn undo_cant_bring_back_a_swept_terrain() {
    assets::test_dir();
    let _one = assets::SWEEPS.lock().unwrap_or_else(|e| e.into_inner());
    let (day, week) = (86_400, Duration::from_secs(7 * 86_400));
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().to_path_buf());
    let id = store.create();
    let mut s = crate::scene::new_scene();
    // 47 a side: no other test keeps heights this size.
    let x = terrain::keep(&Heights::flat(47, 0.3)).unwrap();
    let at = Transform {
        size: Vec3::new(4.0, 1.0, 4.0),
        ..Transform::default()
    };
    let tid = s.add(
        ObjectKind::Terrain(TerrainSpec::new(x.clone(), 47)),
        at,
        Material::default(),
    );
    store.save(&id, &s, None).unwrap();
    assets::age(&assets::path(&x).unwrap(), 10 * day);
    let mut e = Editor::new(store.clone());
    e.on(Input::Resize(WIN), None);
    e.open_kept(id).unwrap();
    let saver = crate::io::saver::Saver::start(store, |e| panic!("save failed: {e}"));
    let stroke = |e: &mut Editor| {
        assert!(e.begin_stroke(tid));
        e.stroke_at(glam::Vec2::ZERO, 0.05);
        e.end_stroke();
        saver.send(e.due_save(true).unwrap());
        saver.flush();
    };
    // A stroke: the kept scene names only the new heights.
    stroke(&mut e);
    let y = tspec(&e, tid).heights.clone();
    assert_ne!(y, x);
    // Another drop starts and sweeps.
    assets::sweep(dir.path(), week);
    assert!(assets::path(&x).is_some(), "named at open: young");
    // Days later (a long session), another stroke and its save.
    assets::age(&assets::path(&x).unwrap(), 10 * day);
    assets::age(&assets::path(&y).unwrap(), 10 * day);
    stroke(&mut e);
    assets::sweep(dir.path(), week);
    assert!(assets::path(&x).is_some(), "an undo step names it: young");
    assert!(assets::path(&y).is_some(), "an undo step names it: young");
    e.undo();
    e.undo();
    assert_eq!(tspec(&e, tid).heights, x);
    saver.finish();
}

/// A second erosion press on a terrain whose erosion is still running is
/// ignored, until that one lands (or fails, or the scene closes).
#[test]
fn a_second_erosion_press_waits_for_the_first() {
    let (mut e, _d) = open();
    let id = add_terrain(&mut e);
    let erodes = |fx: &[Effect]| {
        fx.iter()
            .filter(|f| matches!(f, Effect::Erode { .. }))
            .count()
    };
    assert_eq!(erodes(&press(&mut e, Control::WaterErode)), 1);
    assert_eq!(
        erodes(&press(&mut e, Control::WaterErode)),
        0,
        "one in flight"
    );
    assert_eq!(
        erodes(&press(&mut e, Control::ThermalErode)),
        0,
        "one in flight"
    );
    // Another terrain isn't held up.
    add_terrain(&mut e);
    assert_eq!(erodes(&press(&mut e, Control::ThermalErode)), 1);
    e.selected = Some(id);
    assert_eq!(erodes(&press(&mut e, Control::ThermalErode)), 0);
    // Once it lands (even dropped as stale), the terrain can erode again.
    let sc = e.id.clone().unwrap();
    e.apply_erosion(&sc, id, "stale.png", Ok("other.png".into()));
    assert_eq!(erodes(&press(&mut e, Control::WaterErode)), 1);
}

/// R44: an erosion or heightmap started in one scene is dropped if it
/// lands while another is open, even on a terrain with the same id and
/// heights there.
#[test]
fn results_for_another_scene_are_dropped() {
    let (mut e, _d) = open();
    let id = add_terrain(&mut e);
    let a = e.id.clone().unwrap();
    let from = tspec(&e, id).heights.clone();
    let fx = press(&mut e, Control::WaterErode);
    assert!(matches!(&fx[..], [Effect::Erode { scene, .. }] if *scene == a));
    // Back to the gallery, and a new scene with the same terrain.
    e.close_scene();
    e.new_scene_here();
    let b = e.id.clone().unwrap();
    assert_ne!(a, b);
    assert_eq!(add_terrain(&mut e), id, "the same object id");
    assert_eq!(tspec(&e, id).heights, from, "and the same heights");
    let fx = press(&mut e, Control::WaterErode);
    assert!(
        matches!(&fx[..], [Effect::Erode { scene, .. }] if *scene == b),
        "A's erosion doesn't hold B's up"
    );
    let undo = e.undo.len();
    // 53 a side: no other test keeps heights this size.
    let imported = terrain::keep(&Heights::flat(53, 0.1)).unwrap();
    e.add_heightmap(&a, id, imported.clone());
    assert_eq!(tspec(&e, id).heights, from, "a heightmap for A: dropped");
    let eroded = terrain::keep(&Heights::flat(53, 0.2)).unwrap();
    e.apply_erosion(&a, id, &from, Ok(eroded.clone()));
    assert_eq!(tspec(&e, id).heights, from, "an erosion for A: dropped");
    assert_eq!(e.undo.len(), undo);
    // B's own land.
    e.apply_erosion(&b, id, &from, Ok(eroded.clone()));
    assert_eq!(tspec(&e, id).heights, eroded);
    e.add_heightmap(&b, id, imported.clone());
    assert_eq!(tspec(&e, id).heights, imported);
}

// ---- Groups (stage 4a) ----------------------------------------------------------

/// Leaves just the Ground, then adds a group at (0, 1, 0) turned (0, 45, 0)
/// and sized 2, holding a sphere at local (1, 0, 0). Returns both ids.
fn grouped(e: &mut Editor) -> (u64, u64) {
    let s = e.scene.as_mut().unwrap();
    s.objects.truncate(1);
    let g = s.add(
        ObjectKind::Group,
        crate::scene::Transform {
            pos: Vec3::new(0.0, 1.0, 0.0),
            turn: Vec3::new(0.0, 45.0, 0.0),
            size: Vec3::splat(2.0),
        },
        crate::scene::Material::default(),
    );
    let c = s.add(
        ObjectKind::Shape(Shape::Sphere),
        crate::scene::Transform {
            pos: Vec3::X,
            ..Default::default()
        },
        crate::scene::presets::preset("Plastic").unwrap(),
    );
    s.get_mut(c).unwrap().parent = Some(g);
    (g, c)
}

/// World matrix of the glTF node named `name`, through its parents.
fn glb_world(g: &gltf::Gltf, name: &str) -> Option<glam::Mat4> {
    fn walk(n: gltf::Node, up: glam::Mat4, name: &str) -> Option<glam::Mat4> {
        let m = up * glam::Mat4::from_cols_array_2d(&n.transform().matrix());
        if n.name() == Some(name) {
            return Some(m);
        }
        n.children().find_map(|c| walk(c, m, name))
    }
    g.scenes()
        .next()?
        .nodes()
        .find_map(|n| walk(n, glam::Mat4::IDENTITY, name))
}

#[test]
fn group_child_same_place_everywhere() {
    crate::io::assets::test_dir();
    let (mut e, _d) = open();
    let (g, c) = grouped(&mut e);
    let w = scene(&e).world_matrix(c);
    let centre = w.transform_point3(Vec3::ZERO);
    let r2 = 2f32.sqrt();
    assert!(
        (centre - Vec3::new(r2, 1.0, -r2)).length() < 1e-4,
        "{centre}"
    );
    let top = w.transform_point3(Vec3::Y);
    assert!((top - Vec3::new(r2, 3.0, -r2)).length() < 1e-4, "{top}");

    // The tracer: straight down onto its top.
    let ray = crate::trace::Ray {
        o: top + Vec3::Y * 5.0,
        d: Vec3::NEG_Y,
    };
    let tracer = crate::trace::Tracer::new(scene(&e), (64, 36));
    let (id, t) = tracer.nearest_hit(&ray).expect("the sphere");
    assert_eq!(id, c);
    assert!((ray.at(t) - top).length() < 1e-4, "{}", ray.at(t));

    // The preview draws it with the same matrix.
    let lay = scene(&e).layout();
    let world = lay.world[lay.index(c).unwrap()];
    let m = crate::render::preview::model_of(obj(&e, c), world, Vec3::ZERO, 200.0);
    assert!(m.abs_diff_eq(w, 1e-4), "{m} vs {w}");

    // Picking finds the child; a click selects its group, Alt+click the child.
    let at = scr(&e, centre);
    assert_eq!(e.pick(at), Some(c));
    e.set_tool(Some(Tool::Select));
    e.selected = None;
    e.on(down(at), None);
    up(&mut e, at);
    assert_eq!(e.selected, Some(g));
    e.selected = None;
    let alt = Mods {
        alt: true,
        ..Mods::default()
    };
    e.on(
        Input::Down {
            at,
            button: Button::Primary,
            mods: alt,
        },
        None,
    );
    up(&mut e, at);
    assert_eq!(e.selected, Some(c));

    // GLB: the group is the child's parent node; the world matrix agrees.
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("g.glb");
    crate::io::export::export(scene(&e), None, &p, crate::io::export::Format::Glb).unwrap();
    let gl = gltf::Gltf::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    let gw = glb_world(&gl, "Sphere").expect("sphere node");
    assert!(gw.abs_diff_eq(w, 1e-4), "{gw} vs {w}");
    let group = gl.nodes().find(|n| n.name() == Some("Group")).unwrap();
    assert_eq!(group.children().count(), 1);
    // OBJ bakes it: its highest vertex is the top.
    let p = d.path().join("g.obj");
    crate::io::export::export(scene(&e), Some(g), &p, crate::io::export::Format::Obj).unwrap();
    let ys = std::fs::read_to_string(&p).unwrap();
    let hi = ys
        .lines()
        .filter(|l| l.starts_with("v "))
        .map(|l| l.split(' ').nth(2).unwrap().parse::<f32>().unwrap())
        .fold(f32::MIN, f32::max);
    assert!((hi - 3.0).abs() < 1e-3, "{hi}");

    // Hiding the group hides its child everywhere.
    e.scene.as_mut().unwrap().get_mut(g).unwrap().visible = false;
    let tracer = crate::trace::Tracer::new(scene(&e), (64, 36));
    assert!(tracer.nearest_hit(&ray).is_none_or(|(id, _)| id != c));
    assert_ne!(e.pick(at), Some(c));
}

#[test]
fn group_bounds_union() {
    let (mut e, _d) = open();
    let s = e.scene.as_mut().unwrap();
    let g = s.add(
        ObjectKind::Group,
        crate::scene::Transform {
            pos: Vec3::new(1.0, 0.0, 0.0),
            size: Vec3::splat(2.0),
            ..Default::default()
        },
        crate::scene::Material::default(),
    );
    let mut kid = |kind, pos, size| {
        let id = s.add(
            kind,
            crate::scene::Transform {
                pos,
                size,
                ..Default::default()
            },
            crate::scene::Material::default(),
        );
        s.get_mut(id).unwrap().parent = Some(g);
        id
    };
    // World box (4, 1, -1)..(6, 3, 1).
    let cube = kid(
        ObjectKind::Shape(Shape::Cube),
        Vec3::new(2.0, 1.0, 0.0),
        Vec3::splat(0.5),
    );
    // World box (-3, -1, 0)..(1, 3, 4).
    kid(
        ObjectKind::Shape(Shape::Sphere),
        Vec3::new(-1.0, 0.5, 1.0),
        Vec3::ONE,
    );
    // A light has no bounds.
    kid(
        ObjectKind::Light(crate::scene::Lamp::default()),
        Vec3::splat(20.0),
        Vec3::ONE,
    );
    let near = |a: Vec3, b: Vec3| (a - b).abs().max_element() < 1e-4;
    let (lo, hi) = world_bounds(scene(&e), g).expect("bounds");
    assert!(near(lo, Vec3::new(-3.0, -1.0, -1.0)), "{lo}");
    assert!(near(hi, Vec3::new(6.0, 3.0, 4.0)), "{hi}");
    let (lo, hi) = world_bounds(scene(&e), cube).unwrap();
    assert!(near(lo, Vec3::new(4.0, 1.0, -1.0)) && near(hi, Vec3::new(6.0, 3.0, 1.0)));
    // F fits the union.
    e.selected = Some(g);
    e.on(key('f', false, false), None);
    assert!(
        near(e.view.target, Vec3::new(1.5, 1.0, 1.5)),
        "{}",
        e.view.target
    );
    // An empty group has none.
    let empty = e.scene.as_mut().unwrap().add(
        ObjectKind::Group,
        Default::default(),
        crate::scene::Material::default(),
    );
    assert_eq!(world_bounds(scene(&e), empty), None);
}

#[test]
fn gizmo_drags_a_child_in_its_parents_frame() {
    let (mut e, _d) = open();
    let (g, c) = grouped(&mut e);
    e.set_tool(Some(Tool::Select));
    e.selected = Some(c);
    let w = scene(&e).world_matrix(c);
    let centre = w.transform_point3(Vec3::ZERO);
    // The x handle runs along the group's x axis, from the child's centre.
    let hs = e.gizmo();
    let (_, x) = hs
        .iter()
        .find(|(h, _)| *h == gizmo::Handle::Axis(0))
        .unwrap();
    let c0 = scr(&e, centre);
    assert!((x[0].0 - c0.0).abs() < 1e-2 && (x[0].1 - c0.1).abs() < 1e-2);
    let gx = scene(&e)
        .world_matrix(g)
        .transform_vector3(Vec3::X)
        .normalize();
    let from = scr(&e, centre + gx * 0.5);
    let to = scr(&e, centre + gx * 2.5);
    e.on(down(from), None);
    e.on(Input::Move { at: to }, None);
    up(&mut e, to);
    // 2 world units along the group's x is 1 local unit (it is sized 2).
    let p = obj(&e, c).at.pos;
    assert!((p - Vec3::new(2.0, 0.0, 0.0)).length() < 1e-3, "{p}");
    assert_eq!(obj(&e, g).at.pos, Vec3::new(0.0, 1.0, 0.0));
}

// ---- Multi-select and the scene tools (stage 4a) ------------------------------

use crate::scene::Transform;
use scene_tools::{Edge, SceneTool, decompose};

fn shift() -> Mods {
    Mods {
        shift: true,
        ..Mods::default()
    }
}

/// Shift+click on target `t`.
fn shift_click(e: &mut Editor, t: Target) {
    e.on(
        Input::Down {
            at: (0.0, 0.0),
            button: Button::Primary,
            mods: shift(),
        },
        Some(t),
    );
    up(e, (0.0, 0.0));
}

fn put_shape(e: &mut Editor, s: Shape, at: Transform) -> u64 {
    e.scene.as_mut().unwrap().add(
        ObjectKind::Shape(s),
        at,
        crate::scene::presets::preset("Plastic").unwrap(),
    )
}

fn at(pos: Vec3, turn: Vec3, size: Vec3) -> Transform {
    Transform { pos, turn, size }
}

fn near_m(a: glam::Mat4, b: glam::Mat4) -> bool {
    a.abs_diff_eq(b, 1e-4)
}

/// The new scene's sphere and two cubes, all three selected (sphere first).
fn three(e: &mut Editor) -> [u64; 3] {
    let a = sphere(e);
    let b = put_shape(
        e,
        Shape::Cube,
        at(Vec3::new(3.0, 1.0, 0.0), Vec3::ZERO, Vec3::splat(0.5)),
    );
    let c = put_shape(
        e,
        Shape::Cube,
        at(Vec3::new(-2.0, 2.0, 1.0), Vec3::ZERO, Vec3::ONE),
    );
    e.selected = Some(a);
    e.also = vec![b, c];
    [a, b, c]
}

#[test]
fn shift_click_toggles_the_selection() {
    let (mut e, _d) = open();
    let a = sphere(&e);
    let g = ground(&e);
    click(&mut e, Target::Object(a));
    shift_click(&mut e, Target::Object(g));
    assert_eq!((e.selected, e.also.clone()), (Some(a), vec![g]));
    assert_eq!(e.selection(), vec![a, g]);
    // Again: out.
    shift_click(&mut e, Target::Object(g));
    assert_eq!((e.selected, e.also.clone()), (Some(a), vec![]));
    // The primary out: the next one leads.
    shift_click(&mut e, Target::Object(g));
    shift_click(&mut e, Target::Object(a));
    assert_eq!((e.selected, e.also.clone()), (Some(g), vec![]));
    // A plain click clears the rest.
    shift_click(&mut e, Target::Object(a));
    click(&mut e, Target::Object(a));
    assert_eq!((e.selected, e.also.clone()), (Some(a), vec![]));
    // In the view: Shift+click on the sphere adds it, its group's top.
    e.set_tool(Some(Tool::Select));
    e.selected = Some(g);
    let p = scr(&e, Vec3::new(0.0, 1.0, 0.0));
    e.on(
        Input::Down {
            at: p,
            button: Button::Primary,
            mods: shift(),
        },
        None,
    );
    up(&mut e, p);
    assert_eq!(e.selection(), vec![g, a]);
    assert!(!e.busy(), "no drag starts");
    assert_eq!(obj(&e, a).at.pos, Vec3::new(0.0, 1.0, 0.0));
    // A plain click (no drag) in the view on a selected thing selects
    // just that: here on the primary's gizmo body.
    e.lead(a);
    assert_eq!(e.selection(), vec![a, g]);
    let body = (p.0 - 10.0, p.1 - 10.0);
    e.on(down(body), None);
    up(&mut e, body);
    assert_eq!(e.selection(), vec![a]);
    // Off its gizmo (the pick path), the same.
    e.select(Some(g));
    shift_click(&mut e, Target::Object(a));
    e.lead(a);
    let off = (p.0 + 25.0, p.1 + 25.0);
    e.on(down(off), None);
    up(&mut e, off);
    assert_eq!(e.selection(), vec![a]);
    // A plain click on the sky selects nothing.
    shift_click(&mut e, Target::Object(g));
    e.on(down((400.0, 30.0)), None);
    up(&mut e, (400.0, 30.0));
    assert!(e.selection().is_empty());
    // Undo past an object drops it from the selection.
    let n = put_shape(&mut e, Shape::Cube, Transform::default());
    e.edit(|_| {});
    e.selected = Some(a);
    e.also = vec![n];
    e.edit(|s| s.remove(n));
    e.prune_selection();
    assert_eq!(e.selection(), vec![a]);
}

#[test]
fn selection_actions_one_step() {
    type Act = Box<dyn Fn(&mut Editor)>;
    let acts: Vec<(&str, Act)> = vec![
        ("delete", Box::new(|e| drop(e.on(plain(Key::Delete), None)))),
        (
            "duplicate",
            Box::new(|e| drop(e.on(key('d', true, false), None))),
        ),
        (
            "hide",
            Box::new(|e| {
                let id = e.selected.unwrap();
                click(e, Target::ObjectMenu(id, ObjectAction::Hide));
            }),
        ),
        (
            "group",
            Box::new(|e| drop(e.on(key('g', true, false), None))),
        ),
        (
            "replicate",
            Box::new(|e| {
                e.scene_tool = Some(SceneTool::Replicate);
                press(e, Control::MakeCopies);
            }),
        ),
        (
            "randomize",
            Box::new(|e| {
                e.scene_tool = Some(SceneTool::Randomize);
                press(e, Control::Scatter);
            }),
        ),
        (
            "align",
            Box::new(|e| drop(press(e, Control::AlignTo(0, Edge::Min)))),
        ),
    ];
    for (name, act) in acts {
        let (mut e, _d) = open();
        let ids = three(&mut e);
        let before = scene(&e).clone();
        let steps = e.undo.len();
        act(&mut e);
        assert_eq!(e.undo.len(), steps + 1, "{name}: one step");
        assert_ne!(scene(&e), &before, "{name} changed the scene");
        let s = scene(&e);
        match name {
            "delete" => {
                assert!(ids.iter().all(|i| s.get(*i).is_none()));
                assert!(e.selection().is_empty());
            }
            "duplicate" => {
                assert_eq!(s.objects.len(), before.objects.len() + 3);
                let sel = e.selection();
                assert_eq!(sel.len(), 3, "the copies are selected");
                assert!(sel.iter().all(|i| !ids.contains(i)));
            }
            "hide" => assert!(ids.iter().all(|i| !s.get(*i).unwrap().visible)),
            "group" => {
                let g = e.selected.unwrap();
                assert_eq!(s.get(g).unwrap().kind, ObjectKind::Group);
                assert!(ids.iter().all(|i| s.get(*i).unwrap().parent == Some(g)));
            }
            "replicate" => assert_eq!(s.objects.len(), before.objects.len() + 9),
            "randomize" => {
                assert!(
                    ids.iter()
                        .all(|i| s.get(*i).unwrap().at != before.get(*i).unwrap().at)
                )
            }
            _ => {}
        }
        e.undo();
        assert_eq!(scene(&e), &before, "{name}: undone in one");
    }
}

#[test]
fn decompose_round_trips() {
    for t in [
        Transform::default(),
        at(
            Vec3::new(1.0, -2.0, 3.0),
            Vec3::new(10.0, 20.0, 30.0),
            Vec3::new(1.0, 2.0, 0.5),
        ),
        at(Vec3::ZERO, Vec3::new(-70.0, 135.0, 5.0), Vec3::splat(3.0)),
        at(
            Vec3::X,
            Vec3::new(0.0, 0.0, 90.0),
            Vec3::new(-1.0, 1.0, 1.0),
        ),
    ] {
        let back = decompose(t.matrix());
        assert!(near_m(back.matrix(), t.matrix()), "{t:?} -> {back:?}");
    }
}

#[test]
fn group_keeps_world_placement() {
    let (mut e, _d) = open();
    let s = e.scene.as_mut().unwrap();
    s.objects.truncate(1);
    // A turned, sized cube at the top.
    let a = s.add(
        ObjectKind::Shape(Shape::Cube),
        at(
            Vec3::new(2.0, 1.0, 0.0),
            Vec3::new(10.0, 20.0, 30.0),
            Vec3::new(1.0, 2.0, 1.0),
        ),
        Material::default(),
    );
    // A sphere inside a turned, sized group.
    let old = s.add(
        ObjectKind::Group,
        at(
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.0, 45.0, 0.0),
            Vec3::splat(2.0),
        ),
        Material::default(),
    );
    let b = s.add(
        ObjectKind::Shape(Shape::Sphere),
        at(
            Vec3::new(-2.0, 0.0, 0.0),
            Vec3::new(5.0, 10.0, 15.0),
            Vec3::new(1.0, 0.5, 2.0),
        ),
        Material::default(),
    );
    s.get_mut(b).unwrap().parent = Some(old);
    let first = s.objects.iter().position(|o| o.id == a).unwrap();
    let w = [s.world_matrix(a), s.world_matrix(b)];
    let union = |s: &Scene| {
        let (p, q) = (world_bounds(s, a).unwrap(), world_bounds(s, b).unwrap());
        (p.0.min(q.0), p.1.max(q.1))
    };
    let (lo, hi) = union(s);
    e.selected = Some(b);
    e.also = vec![a];
    let steps = e.undo.len();
    e.group_selection();
    assert_eq!(e.undo.len(), steps + 1);
    let s = scene(&e);
    let g = e.selected.expect("the group is selected");
    assert!(e.also.is_empty());
    assert_eq!(s.objects[first].id, g, "where the first selected was");
    let go = s.get(g).unwrap();
    assert_eq!(go.name, "Group");
    assert_eq!(go.parent, None);
    assert!((go.at.pos - (lo + hi) / 2.0).length() < 1e-5);
    assert_eq!((go.at.turn, go.at.size), (Vec3::ZERO, Vec3::ONE));
    for (id, w) in [a, b].into_iter().zip(w) {
        assert_eq!(s.get(id).unwrap().parent, Some(g));
        assert!(near_m(s.world_matrix(id), w), "{id} moved");
    }
    // A top-level thing keeps its own turn and size exactly.
    assert_eq!(s.get(a).unwrap().at.turn, Vec3::new(10.0, 20.0, 30.0));
    assert_eq!(s.get(a).unwrap().at.size, Vec3::new(1.0, 2.0, 1.0));
    assert!(s.get(old).is_none(), "it left its old group, which went");
    // One thing alone doesn't group.
    let n = scene(&e).objects.len();
    e.also.clear();
    e.group_selection();
    assert_eq!(scene(&e).objects.len(), n);
}

#[test]
fn ungroup_bakes_transform() {
    let (mut e, _d) = open();
    let (g, c) = grouped(&mut e);
    let s = e.scene.as_mut().unwrap();
    let d = s.add(
        ObjectKind::Shape(Shape::Cube),
        at(
            Vec3::new(0.0, 1.0, 1.0),
            Vec3::new(0.0, 0.0, 30.0),
            Vec3::splat(0.5),
        ),
        Material::default(),
    );
    s.get_mut(d).unwrap().parent = Some(g);
    // The group sits in another, moved one.
    let outer = s.add(
        ObjectKind::Group,
        at(Vec3::new(5.0, 0.0, 0.0), Vec3::ZERO, Vec3::ONE),
        Material::default(),
    );
    s.get_mut(g).unwrap().parent = Some(outer);
    let w = [s.world_matrix(c), s.world_matrix(d)];
    let steps = e.undo.len();
    e.ungroup(g);
    assert_eq!(e.undo.len(), steps + 1);
    let s = scene(&e);
    assert!(s.get(g).is_none(), "the group is gone");
    for (id, w) in [c, d].into_iter().zip(w) {
        assert_eq!(s.get(id).unwrap().parent, Some(outer), "into its parent");
        assert!(near_m(s.world_matrix(id), w), "{id} moved");
    }
    assert_eq!(e.selection(), vec![c, d]);
    // A plain move bakes exactly.
    e.ungroup(outer);
    let s = scene(&e);
    assert_eq!(s.get(c).unwrap().parent, None);
    assert!(near_m(s.world_matrix(c), w[0]));
    // Not a group: nothing.
    let n = e.undo.len();
    e.ungroup(c);
    assert_eq!(e.undo.len(), n);
}

#[test]
fn replicate_steps() {
    let (mut e, _d) = open();
    let id = sphere(&e);
    let start = at(
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::new(0.0, 10.0, 0.0),
        Vec3::new(1.0, 2.0, 1.0),
    );
    e.scene.as_mut().unwrap().get_mut(id).unwrap().at = start.clone();
    let n = scene(&e).objects.len();
    let step = at(
        Vec3::new(1.0, 0.0, 2.0),
        Vec3::new(0.0, 30.0, 0.0),
        Vec3::new(1.5, 1.0, 0.5),
    );
    let steps = e.undo.len();
    e.replicate(id, 3, step.clone());
    assert_eq!(e.undo.len(), steps + 1);
    let s = scene(&e);
    assert_eq!(s.objects.len(), n + 3);
    for k in 1..=3 {
        let o = &s.objects[n + k - 1];
        let kf = k as f32;
        assert!((o.at.pos - (start.pos + kf * step.pos)).length() < 1e-5);
        assert!((o.at.turn - (start.turn + kf * step.turn)).length() < 1e-4);
        let size = start.size * Vec3::new(1.5f32.powi(k as i32), 1.0, 0.5f32.powi(k as i32));
        assert!((o.at.size - size).length() < 1e-5, "{} {size}", o.at.size);
        assert_eq!(o.material, obj(&e, id).material);
    }
    // A group replicates whole.
    let (g, c) = grouped(&mut e);
    e.replicate(g, 2, step);
    let s = scene(&e);
    let groups: Vec<_> = s
        .objects
        .iter()
        .filter(|o| o.kind == ObjectKind::Group)
        .collect();
    assert_eq!(groups.len(), 3);
    for o in &groups[1..] {
        let kids = s.children(o.id);
        assert_eq!(kids.len(), 1, "a deep copy");
        assert_eq!(s.get(kids[0]).unwrap().at, obj(&e, c).at);
    }
    // The pill's settings, on the whole selection.
    e.select(Some(c));
    e.replicate.copies = 2;
    let n = scene(&e).objects.len();
    press(&mut e, Control::MakeCopies);
    assert_eq!(scene(&e).objects.len(), n + 2);
    assert_eq!(
        scene(&e).objects.last().unwrap().parent,
        Some(g),
        "a child's copies stay in its group"
    );
}

#[test]
fn align_left_and_center_y() {
    let (mut e, _d) = open();
    let [a, b, c] = three(&mut e);
    // A group in the selection aligns by its union.
    let s = e.scene.as_mut().unwrap();
    let g = s.add(
        ObjectKind::Group,
        at(Vec3::new(1.0, 0.0, 0.0), Vec3::ZERO, Vec3::splat(2.0)),
        Material::default(),
    );
    let k = s.add(
        ObjectKind::Shape(Shape::Cube),
        at(Vec3::new(3.0, 2.0, 0.0), Vec3::ZERO, Vec3::splat(0.5)),
        Material::default(),
    );
    s.get_mut(k).unwrap().parent = Some(g);
    e.also.push(g);
    let bounds = |e: &Editor, id| world_bounds(scene(e), id).unwrap();
    let a0 = bounds(&e, a);
    e.align(0, Edge::Min);
    for id in [b, c, g] {
        assert!((bounds(&e, id).0.x - a0.0.x).abs() < 1e-4, "{id} left");
    }
    let mid = |p: (Vec3, Vec3)| (p.0 + p.1) / 2.0;
    e.align(1, Edge::Center);
    for id in [b, c, g] {
        assert!(
            (mid(bounds(&e, id)).y - mid(a0).y).abs() < 1e-4,
            "{id} middle"
        );
        assert!(
            (bounds(&e, id).0.x - a0.0.x).abs() < 1e-4,
            "{id} still left"
        );
    }
    assert_eq!(bounds(&e, a), a0, "the primary stays");
    e.align(2, Edge::Max);
    assert!((bounds(&e, b).1.z - a0.1.z).abs() < 1e-4, "front");
}

#[test]
fn randomize_seeded() {
    let (mut e, _d) = open();
    let ids = three(&mut e);
    let before = scene(&e).clone();
    let amounts = [2.0, 0.5, 0.4];
    e.randomize(amounts, 7);
    let once = scene(&e).clone();
    e.undo();
    e.randomize(amounts, 7);
    assert_eq!(scene(&e), &once, "same seed, same scatter");
    e.undo();
    e.randomize(amounts, 8);
    assert_ne!(scene(&e), &once, "another seed, another scatter");
    for id in ids {
        let (was, now) = (&before.get(id).unwrap().at, &once.get(id).unwrap().at);
        assert!((now.pos - was.pos).abs().max_element() <= 2.0 + 1e-5);
        assert!((now.turn - was.turn).abs().max_element() <= 90.0 + 1e-4);
        let k = now.size / was.size;
        assert!(
            k.min_element() >= 0.8 - 1e-5 && k.max_element() <= 1.2 + 1e-5,
            "{k}"
        );
        assert!(now.pos != was.pos && now.turn != was.turn && now.size != was.size);
    }
    // Nothing to scatter: no step.
    e.undo();
    let n = e.undo.len();
    e.randomize([0.0; 3], 7);
    assert_eq!(e.undo.len(), n);
    // The pill's settings.
    e.scatter.amounts = amounts;
    e.scatter.seed = 7;
    press(&mut e, Control::Scatter);
    assert_eq!(scene(&e), &once);
    type_in(&mut e, Control::ScatterSeed, "12");
    assert_eq!(e.scatter.seed, 12);
    assert_eq!(scene(&e), &once, "a setting isn't a scene change");
}

#[test]
fn ctrl_g_groups() {
    let (mut e, _d) = open();
    let a = sphere(&e);
    let b = put_shape(&mut e, Shape::Cube, Transform::default());
    click(&mut e, Target::Object(a));
    shift_click(&mut e, Target::Object(b));
    e.on(key('g', true, false), None);
    let g = e.selected.unwrap();
    assert_eq!(obj(&e, g).kind, ObjectKind::Group);
    assert_eq!(scene(&e).children(g), vec![a, b]);
    e.on(key('g', true, true), None);
    assert!(scene(&e).get(g).is_none());
    assert_eq!(obj(&e, a).parent, None);
    assert_eq!(e.selection(), vec![a, b]);
    // From the menu too.
    click(&mut e, Target::ObjectMenu(a, ObjectAction::Group));
    let g = e.selected.unwrap();
    assert_eq!(scene(&e).children(g), vec![a, b]);
    click(&mut e, Target::ObjectMenu(g, ObjectAction::Ungroup));
    assert!(scene(&e).get(g).is_none());
}

#[test]
fn replicate_and_randomize_pills_open_and_close() {
    let (mut e, _d) = open();
    let a = sphere(&e);
    let g = ground(&e);
    e.select(Some(g));
    // From the menu of something not selected: it alone.
    click(&mut e, Target::ObjectMenu(a, ObjectAction::Replicate));
    assert_eq!(e.scene_tool, Some(SceneTool::Replicate));
    assert_eq!(e.selection(), vec![a]);
    type_in(&mut e, Control::Copies, "4");
    assert_eq!(e.replicate.copies, 4);
    type_in(&mut e, Control::RepMove(1), "0.5");
    assert_eq!(e.replicate.step.pos.y, 0.5);
    e.on(esc(), None);
    assert_eq!(e.scene_tool, None, "Esc closes it");
    assert_eq!(e.tool, Some(Tool::Select), "before the tool");
    click(&mut e, Target::ObjectMenu(a, ObjectAction::Randomize));
    assert_eq!(e.scene_tool, Some(SceneTool::Randomize));
    // A press on the view closes it.
    e.on(down((5.0, 5.0)), None);
    up(&mut e, (5.0, 5.0));
    assert_eq!(e.scene_tool, None);
}

// ---- Fix round 1: dragging the selection (R50), exact grouping (R51) --------

/// Press at `from`, drag to `to`, let go.
fn drag(e: &mut Editor, from: (f32, f32), to: (f32, f32)) {
    e.on(down(from), None);
    e.on(Input::Move { at: to }, None);
    up(e, to);
}

fn world_pos(e: &Editor, id: u64) -> Vec3 {
    scene(e).world_matrix(id).w_axis.truncate()
}

/// Each of `ids` moved by the same world amount since `before`, not zero.
fn moved_together(e: &Editor, before: &Scene, ids: &[u64]) -> Vec3 {
    let d = |id| world_pos(e, id) - before.world_matrix(id).w_axis.truncate();
    let first = d(ids[0]);
    assert!(first.length() > 0.05, "it moved: {first}");
    for id in &ids[1..] {
        assert!(
            (d(*id) - first).length() < 1e-3,
            "{id}: {} vs {first}",
            d(*id)
        );
    }
    first
}

#[test]
fn dragging_the_primarys_body_moves_the_selection() {
    let (mut e, _d) = open();
    e.set_tool(Some(Tool::Select));
    let ids = three(&mut e);
    let before = scene(&e).clone();
    let steps = e.undo.len();
    let p = scr(&e, Vec3::new(0.0, 1.0, 0.0));
    let body = (p.0 - 10.0, p.1 - 10.0);
    drag(&mut e, body, (body.0 + 40.0, body.1));
    moved_together(&e, &before, &ids);
    assert_eq!(e.undo.len(), steps + 1, "one step");
    assert_eq!(e.selection(), ids.to_vec(), "a drag keeps the selection");
    e.undo();
    assert_eq!(scene(&e), &before);
}

#[test]
fn dragging_a_move_arrow_moves_the_selection() {
    let (mut e, _d) = open();
    e.set_tool(Some(Tool::Select));
    let ids = three(&mut e);
    let before = scene(&e).clone();
    let hs = e.gizmo();
    let (_, x) = hs
        .iter()
        .find(|(h, _)| *h == gizmo::Handle::Axis(0))
        .unwrap();
    let mid = ((x[0].0 + x[1].0) / 2.0, (x[0].1 + x[1].1) / 2.0);
    drag(&mut e, mid, (mid.0 + 40.0, mid.1));
    let d = moved_together(&e, &before, &ids);
    assert!(d.y.abs() < 1e-4 && d.z.abs() < 1e-4, "along x: {d}");
    assert_eq!(e.selection(), ids.to_vec());
}

#[test]
fn dragging_a_selected_other_moves_them_all() {
    let (mut e, _d) = open();
    e.set_tool(Some(Tool::Select));
    let [a, b, c] = three(&mut e);
    let before = scene(&e).clone();
    let p = scr(&e, Vec3::new(3.0, 1.0, 0.0));
    drag(&mut e, p, (p.0, p.1 - 30.0));
    moved_together(&e, &before, &[a, b, c]);
    assert_eq!(e.selected, Some(b), "it leads");
    assert_eq!(e.selection().len(), 3);
}

#[test]
fn a_child_in_a_scaled_group_moves_by_the_same_world_amount() {
    let (mut e, _d) = open();
    e.set_tool(Some(Tool::Select));
    let (_, c) = grouped(&mut e);
    let k = put_shape(
        &mut e,
        Shape::Cube,
        at(Vec3::new(-3.0, 1.0, 0.0), Vec3::ZERO, Vec3::splat(0.5)),
    );
    e.selected = Some(k);
    e.also = vec![c];
    let before = scene(&e).clone();
    let p = scr(&e, Vec3::new(-3.0, 1.0, 0.0));
    let body = (p.0 - 10.0, p.1 - 10.0);
    drag(&mut e, body, (body.0 + 40.0, body.1 + 10.0));
    moved_together(&e, &before, &[k, c]);
}

#[test]
fn a_click_without_a_drag_selects_only_that() {
    let (mut e, _d) = open();
    e.set_tool(Some(Tool::Select));
    let [a, b, _] = three(&mut e);
    let before = scene(&e).clone();
    let p = scr(&e, Vec3::new(3.0, 1.0, 0.0));
    drag(&mut e, p, p);
    assert_eq!(e.selection(), vec![b]);
    assert_eq!(scene(&e), &before);
    // The primary's body, the same.
    e.select_all(&[a, b]);
    let q = scr(&e, Vec3::new(0.0, 1.0, 0.0));
    let body = (q.0 - 10.0, q.1 - 10.0);
    drag(&mut e, body, body);
    assert_eq!(e.selection(), vec![a]);
}

/// Just the Ground, then a group sized (2, 1, 0.5) and turned 30° about y
/// holding a cube turned `z`° about z, and a cube at the top. Returns
/// (group, child, top).
fn uneven(e: &mut Editor, z: f32) -> (u64, u64, u64) {
    let s = e.scene.as_mut().unwrap();
    s.objects.truncate(1);
    let g = s.add(
        ObjectKind::Group,
        at(
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(0.0, 30.0, 0.0),
            Vec3::new(2.0, 1.0, 0.5),
        ),
        Material::default(),
    );
    let kid = s.add(
        ObjectKind::Shape(Shape::Cube),
        at(
            Vec3::new(0.5, 0.0, 1.0),
            Vec3::new(0.0, 0.0, z),
            Vec3::splat(0.5),
        ),
        Material::default(),
    );
    s.get_mut(kid).unwrap().parent = Some(g);
    let top = s.add(
        ObjectKind::Shape(Shape::Cube),
        at(Vec3::new(-3.0, 1.0, 0.0), Vec3::ZERO, Vec3::ONE),
        Material::default(),
    );
    (g, kid, top)
}

#[test]
fn group_and_ungroup_keep_shapes_or_refuse() {
    for z in [0.0, 90.0, 30.0] {
        let exact = z != 30.0;
        // Grouping the child (out of its uneven group) with another.
        let (mut e, _d) = open();
        let (_, kid, top) = uneven(&mut e, z);
        let before = scene(&e).clone();
        e.select_all(&[top, kid]);
        let steps = e.undo.len();
        e.group_selection();
        if exact {
            assert_eq!(e.undo.len(), steps + 1, "{z}: grouped");
            assert_ne!(obj(&e, kid).parent, before.get(kid).unwrap().parent);
            for id in [kid, top] {
                assert!(near_m(scene(&e).world_matrix(id), before.world_matrix(id)));
            }
        } else {
            assert_eq!(e.undo.len(), steps, "{z}: refused");
            assert_eq!(scene(&e), &before);
            assert_eq!(e.note.as_ref().unwrap().0, scene_tools::CANT_GROUP);
            assert_eq!(
                scene_tools::CANT_GROUP,
                "Those can't be grouped without changing their shape."
            );
        }
        // Ungrouping the uneven group.
        let (mut e, _d) = open();
        let (g, kid, _) = uneven(&mut e, z);
        let before = scene(&e).clone();
        let steps = e.undo.len();
        e.ungroup(g);
        if exact {
            assert_eq!(e.undo.len(), steps + 1, "{z}: ungrouped");
            assert!(scene(&e).get(g).is_none());
            assert!(near_m(
                scene(&e).world_matrix(kid),
                before.world_matrix(kid)
            ));
        } else {
            assert_eq!(e.undo.len(), steps, "{z}: refused");
            assert_eq!(scene(&e), &before);
            assert_eq!(
                e.note.as_ref().unwrap().0,
                "That group can't be ungrouped without changing its parts' shapes."
            );
        }
    }
}

#[test]
fn shift_click_with_the_terrain_tool_toggles() {
    let (mut e, _d) = open();
    let a = sphere(&e);
    let g = ground(&e);
    e.select(Some(g));
    e.set_tool(Some(Tool::Terrain));
    let p = scr(&e, Vec3::new(0.0, 1.0, 0.0));
    e.on(
        Input::Down {
            at: p,
            button: Button::Primary,
            mods: shift(),
        },
        None,
    );
    up(&mut e, p);
    assert_eq!(e.selection(), vec![g, a]);
    assert!(!e.busy());
}

#[test]
fn add_shaped_lights_and_turn_them() {
    use crate::scene::LampShape;
    let (mut e, _d) = open();
    for (item, shape) in [
        (AddItem::SpotLight, LampShape::SPOT),
        (AddItem::SquareLight, LampShape::SQUARE),
        (AddItem::AreaLight, LampShape::AREA),
        (AddItem::Light, LampShape::Point),
    ] {
        click(&mut e, Target::Add(item));
        let o = scene(&e).objects.last().unwrap();
        let ObjectKind::Light(l) = &o.kind else {
            panic!("{item:?} added {:?}", o.kind)
        };
        assert_eq!(l.shape, shape);
        assert_eq!(o.name, item.label(), "named by shape");
        assert!((o.at.pos.y - 3.0).abs() < 1e-6);
        assert_eq!(e.selected, Some(o.id));
        // Every light moves; all but a point light turn; none size.
        let turns = shape != LampShape::Point;
        e.set_tool(Some(Tool::Select));
        assert_eq!(e.gizmo_mode(), Some(gizmo::Mode::Move));
        e.set_tool(Some(Tool::Turn));
        assert_eq!(e.gizmo_mode().is_some(), turns, "{item:?}");
        e.set_tool(Some(Tool::Size));
        assert_eq!(e.gizmo_mode(), None);
    }
    // A gel is one undo step, and keeps its scale across patterns.
    click(&mut e, Target::Add(AddItem::SpotLight));
    let id = e.selected.unwrap();
    press(&mut e, Control::Gel(crate::scene::Pattern::Checker));
    e.set_number(Control::GelScale, 2.5);
    press(&mut e, Control::Gel(crate::scene::Pattern::Wood));
    let ObjectKind::Light(l) = &obj(&e, id).kind else {
        unreachable!()
    };
    let g = l.gel.clone().unwrap();
    assert_eq!((g.pattern, g.scale), (crate::scene::Pattern::Wood, 2.5));
    e.undo();
    let ObjectKind::Light(l) = &obj(&e, id).kind else {
        unreachable!()
    };
    assert_eq!(
        l.gel.as_ref().unwrap().pattern,
        crate::scene::Pattern::Checker
    );
    // Gel scale has nothing to show without a gel.
    press(&mut e, Control::Gel(crate::scene::Pattern::None));
    assert_eq!(e.number(Control::GelScale), None);
}

#[test]
fn effects_are_undoable_scene_edits() {
    let (mut e, _d) = open();
    click(&mut e, Target::SceneMenu(SceneAction::RenderSize));
    click(&mut e, Target::SceneMenu(SceneAction::Effects));
    assert!(e.effects_open && !e.sizes_open, "one scene pill at a time");
    let before = scene(&e).effects.clone();
    assert_eq!(before, crate::scene::Effects::default());
    type On = fn(&crate::scene::Effects) -> bool;
    let switches: [(Control, On); 4] = [
        (Control::SoftShadows, |f| f.soft_shadows),
        (Control::BlurredReflections, |f| f.blurred_reflections),
        (Control::DepthBlur, |f| f.depth_blur),
        (Control::SkyLight, |f| f.sky_light),
    ];
    for (c, on) in switches {
        press(&mut e, c);
        assert!(on(&scene(&e).effects), "{c:?} on");
        e.undo();
        assert!(!on(&scene(&e).effects), "{c:?} undone");
        press(&mut e, c);
    }
    // Numbers, held to their ranges.
    for (c, v, want) in [
        (Control::SunSize, 50.0, 10.0),
        (Control::SunSize, 0.0, 0.1),
        (Control::Aperture, 2.0, 1.0),
        (Control::Focus, 0.0, 0.1),
        (Control::Focus, 5000.0, 1000.0),
        (Control::SkyLightAmount, -1.0, 0.0),
        (Control::SkyLightAmount, 0.75, 0.75),
    ] {
        type_in(&mut e, c, &v.to_string());
        assert_eq!(e.number(c), Some(want), "{c:?} {v}");
    }
    let f = &scene(&e).effects;
    assert_eq!(
        (f.sun_size, f.aperture, f.focus, f.sky_light_amount),
        (0.1, 1.0, 1000.0, 0.75)
    );
    e.undo();
    assert_eq!(scene(&e).effects.sky_light_amount, 0.0);
    // Esc closes the pill.
    e.on(esc(), None);
    assert!(!e.effects_open);
}

#[test]
fn reflection_blur_is_a_material_number() {
    let (mut e, _d) = open();
    let id = sphere(&e);
    e.select(Some(id));
    assert_eq!(e.number(Control::ReflectionBlur), Some(0.0));
    e.set_number(Control::ReflectionBlur, 0.4);
    assert_eq!(scene(&e).get(id).unwrap().material.blur, 0.4);
    e.set_number(Control::ReflectionBlur, 3.0);
    assert_eq!(scene(&e).get(id).unwrap().material.blur, 1.0);
    e.undo();
    assert_eq!(scene(&e).get(id).unwrap().material.blur, 0.4);
}

#[test]
fn time_of_day_row_moves_sun() {
    let (mut e, _d) = open();
    e.set_tool(Some(Tool::Sky));
    assert_eq!(scene(&e).sky.time, None);
    // With no time set, the row reads the hour for the sun's elevation
    // (R58): 35° in the morning (azimuth 135°).
    let want = 6.0 + 12.0 * (35.0f32 / 60.0).asin() / std::f32::consts::PI;
    assert!((e.number(Control::TimeOfDay).unwrap() - want).abs() < 1e-4);
    type_in(&mut e, Control::TimeOfDay, "18");
    let sky = &scene(&e).sky;
    assert_eq!(sky.time, Some(18.0));
    assert!(sky.sun_elevation.abs() < 1e-3, "{}", sky.sun_elevation);
    assert!((sky.sun_azimuth - 270.0).abs() < 1e-3);
    assert_eq!(e.number(Control::TimeOfDay), Some(18.0));
    // Held to 0–24; night puts the sun under the horizon.
    type_in(&mut e, Control::TimeOfDay, "30");
    assert_eq!(scene(&e).sky.time, Some(24.0));
    type_in(&mut e, Control::TimeOfDay, "1");
    assert!(scene(&e).sky.sun_elevation < -10.0);
    e.undo();
    assert_eq!(scene(&e).sky.time, Some(24.0));
    // Dragging the sun on the dome lets go of the time.
    e.on(down((100.0, 50.0)), Some(Target::SunDome(100, 100, 100)));
    up(&mut e, (100.0, 50.0));
    let sky = &scene(&e).sky;
    assert_eq!(sky.time, None);
    assert!((sky.sun_elevation - 45.0).abs() < 1e-3);
    // As does typing the sun's angles.
    type_in(&mut e, Control::TimeOfDay, "12");
    e.set_number(Control::SunEl, 20.0);
    assert_eq!(scene(&e).sky.time, None);
}

#[test]
fn sky_switches_and_numbers_are_undoable() {
    let (mut e, _d) = open();
    e.set_tool(Some(Tool::Sky));
    type On = fn(&crate::scene::Sky) -> bool;
    let switches: [(Control, On); 4] = [
        (Control::Moon, |k| k.moon),
        (Control::Stars, |k| k.stars),
        (Control::Rainbow, |k| k.rainbow),
        (Control::Clouds3d, |k| k.clouds3d),
    ];
    for (c, on) in switches {
        press(&mut e, c);
        assert!(on(&scene(&e).sky), "{c:?} on");
        e.undo();
        assert!(!on(&scene(&e).sky), "{c:?} undone");
        press(&mut e, c);
    }
    for (c, v, want) in [
        (Control::SunGlow, 2.0, 1.0),
        (Control::SunGlow, 0.4, 0.4),
        (Control::MoonPhase, -1.0, 0.0),
        (Control::MoonPhase, 0.25, 0.25),
        (Control::StarDensity, 0.75, 0.75),
        (Control::RainbowStrength, 0.3, 0.3),
        (Control::CloudScale, 0.0, 0.1),
        (Control::CloudScale, 20.0, 10.0),
        (Control::CloudScale, 2.5, 2.5),
        (Control::CloudThickness, 0.0, 1.0),
        (Control::CloudThickness, 900.0, 500.0),
        (Control::CloudThickness, 12.0, 12.0),
        (Control::CloudDensity, 0.0, 0.001),
        (Control::CloudDensity, 3.0, 1.0),
        (Control::CloudDensity, 0.125, 0.125),
    ] {
        type_in(&mut e, c, &v.to_string());
        assert_eq!(e.number(c), Some(want), "{c:?} {v}");
    }
    let k = &scene(&e).sky;
    assert_eq!(
        (k.glow, k.moon_phase, k.star_density, k.rainbow_strength),
        (0.4, 0.25, 0.75, 0.3)
    );
    assert_eq!((k.cloud_thickness, k.cloud_density), (12.0, 0.125));
    assert_eq!(k.cloud_scale, 2.5, "R76: the 2D layer's and the deck's");
    // Undo steps back through the typed numbers.
    e.undo();
    assert_eq!(scene(&e).sky.cloud_density, 1.0);
}

/// R58: with no time set, the row reads the hour that matches the sun's
/// elevation (morning or evening by its azimuth), so nudging it moves the
/// sun smoothly; a sun at or under the horizon reads azimuth / 15.
#[test]
fn time_of_day_reads_the_sun_elevation() {
    let (mut e, _d) = open();
    let mut at = |az: f32, el: f32| {
        let k = &mut e.scene.as_mut().unwrap().sky;
        (k.sun_azimuth, k.sun_elevation, k.time) = (az, el, None);
        e.number(Control::TimeOfDay).unwrap()
    };
    let pi = std::f32::consts::PI;
    let morning = 6.0 + 12.0 * (0.5f32).asin() / pi;
    assert!((at(100.0, 30.0) - morning).abs() < 1e-4);
    assert!((at(260.0, 30.0) - (24.0 - morning)).abs() < 1e-4);
    assert!((at(150.0, 60.0) - 12.0).abs() < 1e-4);
    assert!((at(150.0, 80.0) - 12.0).abs() < 1e-4, "above 60° is noon");
    assert!((at(150.0, 0.0) - 10.0).abs() < 1e-4);
    assert!((at(300.0, -5.0) - 20.0).abs() < 1e-4);
    // A nudge moves the sun only a step's worth (0.1 h ≈ 1.3° here).
    let (az, el) = (135.0, 35.0);
    at(az, el);
    e.nudge(Control::TimeOfDay, 1.0);
    let k = &scene(&e).sky;
    assert!((k.sun_elevation - el).abs() < 1.5, "{}", k.sun_elevation);
    assert!(k.time.is_some());
}

#[test]
fn add_model_one_step_and_fits_2_units() {
    let (mut e, _d) = open();
    assets::test_dir();
    let n = scene(&e).objects.len();
    let fx = click(&mut e, Target::Add(AddItem::Model));
    assert!(fx.contains(&Effect::PickOpen(OpenFor::Model)), "{fx:?}");
    assert_eq!(scene(&e).objects.len(), n, "nothing added yet");
    // A 4 × 2 × 1 box, far off, in two parts.
    let file = "v 10 5 3\nv 14 5 3\nv 14 7 3\nv 10 7 4\n\
                usemtl Side\nf 1 2 3\nusemtl Top\nf 1 3 4\n";
    let (asset, parts) = text_edit::keep_model("Big Box.obj", file.as_bytes()).unwrap();
    assert_eq!(
        parts.iter().map(|p| p.0.as_str()).collect::<Vec<_>>(),
        ["Side", "Top"]
    );
    let (at, _) = e.placement();
    e.add_model("Big Box.obj", asset.clone(), &parts);
    let s = scene(&e);
    assert_eq!(s.objects.len(), n + 3);
    let g = e.selected.expect("the model is selected");
    assert_eq!(obj(&e, g).kind, ObjectKind::Group);
    assert_eq!(obj(&e, g).name, "Big Box");
    let kids = s.children(g);
    assert_eq!(kids.len(), 2);
    for (i, k) in kids.iter().enumerate() {
        let o = obj(&e, *k);
        assert_eq!(
            o.kind,
            ObjectKind::Model(crate::scene::ModelSpec {
                asset: asset.clone(),
                part: i as u32
            })
        );
        assert_eq!(o.name, parts[i].0);
        assert_eq!(o.material, parts[i].1);
    }
    // 2 units at its longest, on the ground, centred where things are added.
    let (lo, hi) = world_bounds(s, g).expect("bounds");
    assert!(((hi - lo).max_element() - 2.0).abs() < 1e-4, "{lo} {hi}");
    assert!(lo.y.abs() < 1e-4, "rests on y = 0: {lo}");
    let mid = (lo + hi) / 2.0;
    assert!(
        (mid.x - at.x).abs() < 1e-4 && (mid.z - at.z).abs() < 1e-4,
        "{mid} {at}"
    );
    // Turning or sizing it works about its middle.
    let gp = obj(&e, g).at.pos;
    assert!(gp.distance(mid) < 1e-4, "{gp} {mid}");
    assert_eq!(e.note.as_ref().unwrap().0, "Imported 2 parts.");
    e.undo();
    assert_eq!(scene(&e).objects.len(), n, "one undo step");

    // A model too big to size down to 2 units (sizes stop at 0.001) still
    // rests on the ground.
    let file = "v 0 0 0\nv 100000 0 0\nv 0 50000 0\nf 1 2 3\n";
    let (asset, parts) = text_edit::keep_model("huge.obj", file.as_bytes()).unwrap();
    e.add_model("huge.obj", asset, &parts);
    let g = e.selected.unwrap();
    let (lo, _) = world_bounds(scene(&e), g).unwrap();
    assert!(lo.y.abs() < 1e-2, "rests on y = 0: {lo}");
    assert_eq!(e.note.as_ref().unwrap().0, "Imported 1 part.");

    // Problems come back as the notes.
    assert_eq!(
        text_edit::keep_model("x.obj", b"junk").unwrap_err(),
        "Saf3D can't open that model."
    );
    let mut big = String::from("v 0 0 0\nv 1 0 0\nv 0 1 0\nf");
    big.push_str(&" 1".repeat(crate::geom::model::TRI_MAX + 3));
    // 5,000 parts that look the same join up to fit.
    let mut many = String::from("v 0 0 0\nv 1 0 0\nv 0 1 0\n");
    for i in 0..5000 {
        many.push_str(&format!("usemtl m{i}\nf 1 2 3\n"));
    }
    let (_, parts) = text_edit::keep_model("many.obj", many.as_bytes()).unwrap();
    assert!(parts.len() <= crate::geom::model::PART_MAX);
    assert_eq!(
        text_edit::keep_model("big.obj", big.as_bytes()).unwrap_err(),
        "That model is too big (largest is 2 million triangles)."
    );
}

/// What a 500-part model costs: reading it, adding it, and each frame's
/// `layout()` and bead build, before and after. `cargo test --release
/// model_500_parts_cost -- --ignored --nocapture`.
#[test]
#[ignore]
fn model_500_parts_cost() {
    use std::fmt::Write as _;
    let (mut e, _d) = open();
    assets::test_dir();
    let frame = |e: &Editor| {
        let mut lay = Vec::new();
        let mut beads = Vec::new();
        for _ in 0..51 {
            let t = Instant::now();
            std::hint::black_box(scene(e).layout());
            lay.push(t.elapsed().as_secs_f64() * 1e3);
            let t = Instant::now();
            std::hint::black_box(crate::ui::build::build(e, WIN));
            beads.push(t.elapsed().as_secs_f64() * 1e3);
        }
        lay.sort_by(f64::total_cmp);
        beads.sort_by(f64::total_cmp);
        (lay[25], beads[25])
    };
    let before = frame(&e);
    let mut file = String::new();
    for i in 0..500 {
        let b = i * 3;
        let _ = write!(
            file,
            "v {i} 0 0\nv {i}.5 0 0\nv {i} 1 0\nusemtl m{i}\nf {} {} {}\n",
            b + 1,
            b + 2,
            b + 3
        );
    }
    let t = Instant::now();
    let (asset, parts) = text_edit::keep_model("many.obj", file.as_bytes()).unwrap();
    let keep = t.elapsed().as_secs_f64() * 1e3;
    let t = Instant::now();
    e.add_model("many.obj", asset, &parts);
    let add = t.elapsed().as_secs_f64() * 1e3;
    assert_eq!(scene(&e).objects.len(), 2 + 1 + 500);
    let after = frame(&e);
    eprintln!(
        "keep_model {keep:.2} ms, add_model {add:.2} ms; median layout {:.3} → {:.3} ms, \
         bead build {:.3} → {:.3} ms",
        before.0, after.0, before.1, after.1
    );
}

// ---- Final fix wave (stage 4a) ----------------------------------------------

/// Adds a model of three one-triangle parts (one material each) and turns
/// and sizes its group. Returns the group and its parts.
fn model3(e: &mut Editor) -> (u64, Vec<u64>) {
    crate::io::assets::test_dir();
    let mut file = String::new();
    for i in 0..3 {
        let b = i * 3;
        file += &format!(
            "v {i} 0 0\nv {i}.5 0 0\nv {i} 1 {i}\nusemtl m{i}\nf {} {} {}\n",
            b + 1,
            b + 2,
            b + 3
        );
    }
    let (asset, parts) = text_edit::keep_model("three.obj", file.as_bytes()).unwrap();
    e.add_model("three.obj", asset, &parts);
    let g = e.selected.expect("the model is selected");
    let s = e.scene.as_mut().unwrap();
    let o = s.get_mut(g).unwrap();
    o.at.turn = Vec3::new(10.0, 30.0, 0.0);
    o.at.set_size(Vec3::splat(1.5));
    o.at.pos += Vec3::new(1.0, 0.5, -2.0);
    let kids = s.children(g);
    assert_eq!(kids.len(), 3);
    (g, kids)
}

/// No group in `s` is empty.
fn no_empty_group(s: &Scene) -> bool {
    s.objects
        .iter()
        .all(|o| o.kind != ObjectKind::Group || !s.children(o.id).is_empty())
}

#[test]
fn grouping_parts_of_a_model_nests_in_it() {
    let (mut e, _d) = open();
    let (g, kids) = model3(&mut e);
    let s = scene(&e);
    let w: Vec<_> = kids.iter().map(|k| s.world_matrix(*k)).collect();
    let turns: Vec<_> = kids.iter().map(|k| s.get(*k).unwrap().at.clone()).collect();
    let (p, q) = (
        world_bounds(s, kids[0]).unwrap(),
        world_bounds(s, kids[1]).unwrap(),
    );
    let mid = (p.0.min(q.0) + p.1.max(q.1)) / 2.0;
    e.selected = Some(kids[0]);
    e.also = vec![kids[1]];
    let steps = e.undo.len();
    e.group_selection();
    assert_eq!(e.undo.len(), steps + 1, "one step");
    let s = scene(&e);
    let n = e.selected.expect("the new group is selected");
    assert_eq!(s.get(n).unwrap().kind, ObjectKind::Group);
    assert_eq!(s.get(n).unwrap().parent, Some(g), "inside the model");
    assert_eq!(s.children(g), vec![n, kids[2]]);
    assert_eq!(s.children(n), vec![kids[0], kids[1]]);
    assert!(
        (s.world_matrix(n).w_axis.truncate() - mid).length() < 1e-4,
        "its origin is the middle of their bounds"
    );
    for (k, w) in kids.iter().zip(&w) {
        assert!(near_m(s.world_matrix(*k), *w), "{k} moved");
    }
    // In the model's frame they only moved: turn and size exact.
    for (k, was) in kids[..2].iter().zip(&turns) {
        let now = &s.get(*k).unwrap().at;
        assert_eq!((now.turn, now.size), (was.turn, was.size));
    }
    // Moving the model takes them along.
    assert!(s.top_level(kids[0]) == g && s.top_level(kids[1]) == g);
}

#[test]
fn grouping_leaves_no_empty_group() {
    let (mut e, _d) = open();
    let (g, kids) = model3(&mut e);
    // Every part of the model: a group in it, not an empty shell beside.
    e.selected = Some(kids[0]);
    e.also = kids[1..].to_vec();
    e.group_selection();
    let s = scene(&e);
    let n = e.selected.unwrap();
    assert_eq!(s.get(n).unwrap().parent, Some(g));
    assert_eq!(s.children(g), vec![n]);
    assert_eq!(s.children(n), kids);
    assert!(no_empty_group(s));
    e.undo();
    // Parts with something outside the model: the new group is at the
    // top, and the emptied model goes, in the same step.
    let sph = sphere(&e);
    let before = scene(&e).clone();
    let w: Vec<_> = kids.iter().map(|k| before.world_matrix(*k)).collect();
    e.selected = Some(kids[0]);
    e.also = vec![kids[1], kids[2], sph];
    let steps = e.undo.len();
    e.group_selection();
    assert_eq!(e.undo.len(), steps + 1, "one step");
    let s = scene(&e);
    let n = e.selected.unwrap();
    assert_eq!(s.get(n).unwrap().parent, None);
    assert!(s.get(g).is_none(), "the emptied model is gone");
    assert!(no_empty_group(s));
    for (k, w) in kids.iter().zip(&w) {
        assert!(near_m(s.world_matrix(*k), *w), "{k} moved");
    }
    e.undo();
    assert_eq!(scene(&e), &before, "undo brings it back");
}

#[test]
fn ungrouping_leaves_no_empty_group() {
    let (mut e, _d) = open();
    let s = e.scene.as_mut().unwrap();
    let outer = s.add(ObjectKind::Group, Default::default(), Material::default());
    let inner = s.add(ObjectKind::Group, Default::default(), Material::default());
    s.get_mut(inner).unwrap().parent = Some(outer);
    let steps = e.undo.len();
    e.ungroup(inner);
    assert_eq!(e.undo.len(), steps + 1);
    let s = scene(&e);
    assert!(s.get(inner).is_none() && s.get(outer).is_none());
    assert!(no_empty_group(s));
}

#[test]
fn deleting_a_groups_last_thing_deletes_the_group() {
    let (mut e, _d) = open();
    let (g, c) = grouped(&mut e);
    // The group sits alone in another.
    let s = e.scene.as_mut().unwrap();
    let outer = s.add(ObjectKind::Group, Default::default(), Material::default());
    s.get_mut(g).unwrap().parent = Some(outer);
    let d = s.add(
        ObjectKind::Shape(Shape::Cube),
        Default::default(),
        Material::default(),
    );
    s.get_mut(d).unwrap().parent = Some(g);
    let before = scene(&e).clone();
    // Not the last: the group stays.
    e.select(Some(d));
    click(&mut e, Target::ObjectMenu(d, ObjectAction::Delete));
    assert!(scene(&e).get(g).is_some());
    // The last: it and the group it was alone in go, in one step.
    e.select(Some(c));
    let steps = e.undo.len();
    click(&mut e, Target::ObjectMenu(c, ObjectAction::Delete));
    assert_eq!(e.undo.len(), steps + 1);
    let s = scene(&e);
    assert!(s.get(c).is_none() && s.get(g).is_none() && s.get(outer).is_none());
    assert!(no_empty_group(s));
    assert_eq!(e.selected, None);
    e.undo();
    e.undo();
    assert_eq!(scene(&e), &before);
}

#[test]
fn replicate_and_randomize_keep_light_size() {
    let (mut e, _d) = open();
    let l = e.scene.as_mut().unwrap().add(
        ObjectKind::Light(crate::scene::Lamp::point([1.0; 3], 5.0, 20.0)),
        at(Vec3::new(0.0, 3.0, 0.0), Vec3::ZERO, Vec3::ONE),
        Material::default(),
    );
    let n = scene(&e).objects.len();
    e.replicate(l, 2, at(Vec3::X, Vec3::ZERO, Vec3::splat(2.0)));
    let s = scene(&e);
    for (k, o) in s.objects[n..].iter().enumerate() {
        assert_eq!(o.at.size, Vec3::ONE, "a light has no size");
        assert_eq!(o.at.pos, Vec3::new(1.0 + k as f32, 3.0, 0.0));
    }
    e.select(Some(l));
    e.randomize([1.0, 0.5, 0.5], 3);
    let o = obj(&e, l);
    assert_eq!(o.at.size, Vec3::ONE, "a light has no size");
    assert_ne!(o.at.pos, Vec3::new(0.0, 3.0, 0.0), "it still moves");
}

#[test]
fn missing_model_note() {
    assets::test_dir();
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().to_path_buf());
    let id = store.create();
    let mut s = crate::scene::new_scene();
    s.add(
        ObjectKind::Model(crate::scene::ModelSpec {
            asset: "00000000000000ff-9.glb".into(),
            part: 0,
        }),
        Default::default(),
        Material::default(),
    );
    store.save(&id, &s, None).unwrap();
    let mut e = Editor::new(Store::new(dir.path().to_path_buf()));
    e.open_kept(id).unwrap();
    assert_eq!(
        e.note.as_ref().map(|n| n.0.as_str()),
        Some("A picture, logo or model this scene uses is missing.")
    );
}

#[test]
fn texture_picker_set_and_remove() {
    let (mut e, _d) = open();
    let id = sphere(&e);
    click(&mut e, Target::ObjectMenu(id, ObjectAction::EditMaterial));
    // Picture… opens the Picture pill; Esc goes back to the material
    // pill, and Esc again closes that.
    press(&mut e, Control::Sub(MaterialSub::Picture));
    assert_eq!(e.material_sub, Some(MaterialSub::Picture));
    e.on(esc(), None);
    assert!(e.material_open && e.material_sub.is_none());
    e.on(esc(), None);
    assert!(!e.material_open);
    click(&mut e, Target::ObjectMenu(id, ObjectAction::EditMaterial));
    press(&mut e, Control::Sub(MaterialSub::Picture));
    // Choose picture… asks the app for a picture.
    assert_eq!(
        press(&mut e, Control::TexturePick),
        vec![Effect::PickOpen(OpenFor::Texture)]
    );
    // Setting it is one undo step: the file's stem, Box, scale 1.
    let before = obj(&e, id).material.clone();
    let steps = e.undo.len();
    e.set_texture("Bricks.png", "00000000000000aa-1.png".into());
    let t = obj(&e, id).material.texture.clone().expect("set");
    assert_eq!(
        (t.asset.as_str(), t.name.as_str(), t.mapping, t.scale),
        ("00000000000000aa-1.png", "Bricks", Mapping::Box, 1.0)
    );
    assert_eq!(e.undo.len(), steps + 1);
    press(&mut e, Control::TextureMapping(Mapping::Sphere));
    e.set_number(Control::TextureScale, 2.5);
    e.set_number(Control::TextureScale, 500.0);
    let t = obj(&e, id).material.texture.clone().unwrap();
    assert_eq!((t.mapping, t.scale), (Mapping::Sphere, 100.0));
    // Another picture keeps the mapping and scale.
    e.set_texture("Wood", "00000000000000bb-1.png".into());
    let t = obj(&e, id).material.texture.clone().unwrap();
    assert_eq!(
        (t.name.as_str(), t.mapping, t.scale),
        ("Wood", Mapping::Sphere, 100.0)
    );
    // Remove takes it away; undo brings it back.
    press(&mut e, Control::TextureRemove);
    assert_eq!(obj(&e, id).material.texture, None);
    assert_eq!(e.number(Control::TextureScale), None);
    e.undo();
    assert!(obj(&e, id).material.texture.is_some());
    for _ in 0..5 {
        e.undo();
    }
    assert_eq!(obj(&e, id).material, before);
    // On a terrain, the band the pill edits.
    let ter = add_terrain(&mut e);
    press(&mut e, Control::Look(MaterialFor::Cliffs));
    assert_eq!(
        e.material_sub, None,
        "a Look row opens the material pill itself"
    );
    e.set_texture("Rock.jpg", "00000000000000cc-1.png".into());
    let look = &tspec(&e, ter).look;
    assert_eq!(look.cliffs.texture.as_ref().unwrap().name, "Rock");
    assert_eq!(
        (look.flats.texture.clone(), look.peaks.texture.clone()),
        (None, None)
    );
    assert_eq!(obj(&e, ter).material.texture, None);
}

/// A picked texture lands on the material the pill edited when Choose
/// picture… was pressed, whatever is selected by then; it's dropped if
/// that object is gone or another scene is open (like R44).
#[test]
fn a_texture_lands_where_it_was_picked_for() {
    let (mut e, _d) = open();
    let (sph, gr) = (sphere(&e), ground(&e));
    assert_eq!(e.texture_target(), None, "nothing selected");
    click(&mut e, Target::ObjectMenu(sph, ObjectAction::EditMaterial));
    let at = e.texture_target().expect("the sphere's material");
    assert_eq!(at, (e.id.clone().unwrap(), sph, MaterialFor::Object));
    // Another object selected meanwhile: still the sphere.
    click(&mut e, Target::ObjectMenu(gr, ObjectAction::EditMaterial));
    let steps = e.undo.len();
    e.set_texture_for(&at, "Bricks.png", "00000000000000aa-1.png".into());
    assert_eq!(
        obj(&e, sph).material.texture.as_ref().unwrap().name,
        "Bricks"
    );
    assert_eq!(obj(&e, gr).material.texture, None);
    assert_eq!(e.undo.len(), steps + 1);
    // A terrain band: the one open then, not now.
    let ter = add_terrain(&mut e);
    press(&mut e, Control::Look(MaterialFor::Cliffs));
    let band = e.texture_target().unwrap();
    press(&mut e, Control::Look(MaterialFor::Peaks));
    e.set_texture_for(&band, "Rock.jpg", "00000000000000cc-1.png".into());
    let look = &tspec(&e, ter).look;
    assert_eq!(look.cliffs.texture.as_ref().unwrap().name, "Rock");
    assert_eq!(look.peaks.texture, None);
    // The sphere deleted: dropped, no undo step.
    e.scene.as_mut().unwrap().objects.retain(|o| o.id != sph);
    let steps = e.undo.len();
    e.set_texture_for(&at, "Wood.png", "00000000000000bb-1.png".into());
    assert_eq!(e.undo.len(), steps);
    // Another scene with the same object ids: dropped.
    e.close_scene();
    e.new_scene_here();
    let sph2 = sphere(&e);
    assert_eq!(sph2, sph, "the same id");
    e.set_texture_for(&at, "Wood.png", "00000000000000bb-1.png".into());
    assert_eq!(obj(&e, sph2).material.texture, None);
}

// ---- Layers ---------------------------------------------------------------------

fn layers(e: &Editor, id: u64) -> Vec<crate::scene::Layer> {
    obj(e, id).material.layers.clone()
}

#[test]
fn four_layers_max() {
    use crate::scene::{Drive, Layer, MAX_LAYERS, Pattern};
    let (mut e, _d) = open();
    let id = sphere(&e);
    click(&mut e, Target::ObjectMenu(id, ObjectAction::EditMaterial));
    press(&mut e, Control::Sub(MaterialSub::Layers));
    assert_eq!(e.material_sub, Some(MaterialSub::Layers));
    // A new layer: Noise, changing the color, all of it, scale 1, in the
    // second color.
    let second = obj(&e, id).material.colour2;
    press(&mut e, Control::LayerAdd);
    assert_eq!(
        layers(&e, id),
        [Layer {
            pattern: Pattern::Noise,
            drives: Drive::Colour,
            amount: 1.0,
            scale: 1.0,
            colour: second,
        }]
    );
    // No more than four.
    let steps = e.undo.len();
    for _ in 0..5 {
        press(&mut e, Control::LayerAdd);
    }
    assert_eq!(layers(&e, id).len(), MAX_LAYERS);
    assert_eq!(e.undo.len(), steps + 3, "a fifth isn't a step");
    // A hand-edited scene or preset with more keeps the first four.
    let mut json: serde_json::Value =
        serde_json::from_str(&scene(&e).to_json()).expect("scene json");
    let ls = json["objects"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|o| o["id"] == id)
        .unwrap()["material"]["layers"]
        .as_array_mut()
        .unwrap();
    ls.extend(ls.clone());
    assert_eq!(ls.len(), 8);
    let s = crate::scene::Scene::from_json(&json.to_string()).expect("loads");
    assert_eq!(s.get(id).unwrap().material.layers.len(), MAX_LAYERS);
    let mut m = serde_json::to_value(&obj(&e, id).material).unwrap();
    let ls = m["layers"].as_array_mut().unwrap();
    ls.extend(ls.clone());
    let m: crate::scene::Material = serde_json::from_value(m).unwrap();
    assert_eq!(m.layers.len(), MAX_LAYERS);
}

#[test]
fn layer_edits_undo() {
    use crate::scene::{Drive, Pattern};
    let (mut e, _d) = open();
    let id = sphere(&e);
    click(&mut e, Target::ObjectMenu(id, ObjectAction::EditMaterial));
    press(&mut e, Control::Sub(MaterialSub::Layers));
    // Layers… opens the Layers pill; Esc goes back to the material pill.
    e.on(esc(), None);
    assert!(e.material_open && e.material_sub.is_none());
    press(&mut e, Control::Sub(MaterialSub::Layers));
    let before = obj(&e, id).material.clone();
    let steps = e.undo.len();
    press(&mut e, Control::LayerAdd);
    press(&mut e, Control::LayerAdd);
    press(&mut e, Control::LayerPattern(1, Pattern::Marble));
    press(&mut e, Control::LayerDrive(1, Drive::Gloss));
    e.set_number(Control::LayerAmount(1), 0.4);
    e.set_number(Control::LayerAmount(0), -3.0);
    e.set_number(Control::LayerScale(1), 500.0);
    assert_eq!(e.undo.len(), steps + 7, "each edit is one step");
    let l = layers(&e, id);
    assert_eq!((l[1].pattern, l[1].drives), (Pattern::Marble, Drive::Gloss));
    assert_eq!((l[1].amount, l[0].amount, l[1].scale), (0.4, 0.0, 100.0));
    assert_eq!(e.number(Control::LayerScale(1)), Some(100.0));
    assert_eq!(e.number(Control::LayerAmount(2)), None, "no third layer");
    // A scrolled run on a number is one step.
    for _ in 0..3 {
        e.on(
            Input::Scroll {
                at: (0.0, 0.0),
                delta: (0.0, -1.0),
                pixels: false,
                mods: Mods::default(),
            },
            Some(Target::Control(Control::LayerAmount(1))),
        );
    }
    assert!((layers(&e, id)[1].amount - 0.37).abs() < 1e-5);
    assert_eq!(e.undo.len(), steps + 8);
    e.undo();
    assert_eq!(layers(&e, id)[1].amount, 0.4);
    // The layer's color wheel.
    press(&mut e, Control::Colour(ColourFor::Layer(0)));
    assert_eq!(e.picker, Some(ColourFor::Layer(0)));
    let c = (200, 200);
    e.on(
        down((200.0 + WHEEL_R, 200.0)),
        Some(Target::Wheel(ColourFor::Layer(0), c.0, c.1)),
    );
    up(&mut e, (0.0, 0.0));
    let red = layers(&e, id)[0].colour;
    assert!(red[0] > 0.5 && red[1] == 0.0 && red[2] == 0.0, "{red:?}");
    assert_eq!(
        e.colour_of(ColourFor::Layer(0)).map(|c| c[1..] == [0, 0]),
        Some(true)
    );
    assert_eq!(e.colour_of(ColourFor::Layer(3)), None);
    // Remove takes the first away (and its wheel); undo brings it back.
    press(&mut e, Control::LayerRemove(0));
    assert_eq!(e.picker, None);
    let l = layers(&e, id);
    assert_eq!((l.len(), l[0].pattern), (1, Pattern::Marble));
    e.undo();
    assert_eq!(layers(&e, id)[0].colour, red);
    while e.undo.len() > steps {
        e.undo();
    }
    assert_eq!(obj(&e, id).material, before);
    // On a terrain, the band the pill edits.
    let ter = add_terrain(&mut e);
    press(&mut e, Control::Look(MaterialFor::Peaks));
    press(&mut e, Control::Sub(MaterialSub::Layers));
    press(&mut e, Control::LayerAdd);
    press(&mut e, Control::LayerDrive(0, Drive::Bump));
    let look = &tspec(&e, ter).look;
    assert_eq!(look.peaks.layers.len(), 1);
    assert_eq!(look.peaks.layers[0].drives, Drive::Bump);
    assert!(look.flats.layers.is_empty() && look.cliffs.layers.is_empty());
    assert!(obj(&e, ter).material.layers.is_empty());
}

#[test]
fn volume_edits_undo() {
    let (mut e, _d) = open();
    let id = sphere(&e);
    click(&mut e, Target::ObjectMenu(id, ObjectAction::EditMaterial));
    press(&mut e, Control::Sub(MaterialSub::Volume));
    assert_eq!(e.material_sub, Some(MaterialSub::Volume));
    // Esc goes back to the material pill.
    e.on(esc(), None);
    assert!(e.material_open && e.material_sub.is_none());
    press(&mut e, Control::Sub(MaterialSub::Volume));
    let before = obj(&e, id).material.clone();
    let steps = e.undo.len();
    // Off: no numbers.
    assert_eq!(e.number(Control::VolumeDensity), None);
    assert_eq!(e.colour_of(ColourFor::Volume), None);
    press(&mut e, Control::Volume);
    let v = obj(&e, id).material.volume.clone().expect("a volume");
    assert_eq!((v.density, v.patchiness), (1.0, 0.5));
    assert_eq!(v.colour, before.colour);
    e.set_number(Control::VolumeDensity, 25.0);
    e.set_number(Control::Patchiness, 0.3);
    assert_eq!(e.undo.len(), steps + 3, "each edit is one step");
    let v = obj(&e, id).material.volume.clone().unwrap();
    assert_eq!((v.density, v.patchiness), (10.0, 0.3));
    e.set_number(Control::VolumeDensity, 0.0);
    assert_eq!(e.number(Control::VolumeDensity), Some(0.01));
    // The volume's color wheel.
    press(&mut e, Control::Colour(ColourFor::Volume));
    assert_eq!(e.picker, Some(ColourFor::Volume));
    let c = (200, 200);
    e.on(
        down((200.0 + WHEEL_R, 200.0)),
        Some(Target::Wheel(ColourFor::Volume, c.0, c.1)),
    );
    up(&mut e, (0.0, 0.0));
    let red = obj(&e, id).material.volume.as_ref().unwrap().colour;
    assert!(red[0] > 0.1 && red[1] == 0.0 && red[2] == 0.0, "{red:?}");
    // Off again takes the volume (and its wheel) away; undo brings it back.
    press(&mut e, Control::Volume);
    assert!(obj(&e, id).material.volume.is_none());
    assert_eq!(e.picker, None);
    e.undo();
    assert_eq!(obj(&e, id).material.volume.as_ref().unwrap().colour, red);
    while e.undo.len() > steps {
        e.undo();
    }
    assert_eq!(obj(&e, id).material, before);
    // On a terrain, the band the pill edits.
    let ter = add_terrain(&mut e);
    press(&mut e, Control::Look(MaterialFor::Flats));
    press(&mut e, Control::Sub(MaterialSub::Volume));
    press(&mut e, Control::Volume);
    let look = &tspec(&e, ter).look;
    assert!(look.flats.volume.is_some());
    assert!(look.peaks.volume.is_none() && obj(&e, ter).material.volume.is_none());
}

/// Where Volume… isn't shown (R67), its controls do nothing.
#[test]
fn volume_controls_need_a_closed_shape() {
    let (mut e, _d) = open();
    let disc = e.scene.as_mut().unwrap().add(
        ObjectKind::Shape(Shape::Disc),
        Default::default(),
        Material::default(),
    );
    e.selected = Some(disc);
    e.material_open = true;
    let steps = e.undo.len();
    press(&mut e, Control::Sub(MaterialSub::Volume));
    assert_eq!(e.material_sub, None);
    press(&mut e, Control::Volume);
    assert!(obj(&e, disc).material.volume.is_none());
    assert_eq!(e.undo.len(), steps);
    // A terrain's Cliffs and Peaks can't; its Flats can.
    let ter = add_terrain(&mut e);
    for band in [MaterialFor::Cliffs, MaterialFor::Peaks] {
        press(&mut e, Control::Look(band));
        press(&mut e, Control::Sub(MaterialSub::Volume));
        assert_eq!(e.material_sub, None, "{band:?}");
        press(&mut e, Control::Volume);
        let look = &tspec(&e, ter).look;
        assert!(look.cliffs.volume.is_none() && look.peaks.volume.is_none());
    }
    press(&mut e, Control::Look(MaterialFor::Flats));
    press(&mut e, Control::Sub(MaterialSub::Volume));
    assert_eq!(e.material_sub, Some(MaterialSub::Volume));
}

/// Where Picture… and Layers… aren't shown (M2), their controls do
/// nothing: a Picture object shows its own picture, and a volume-filled
/// shape or a cloud plane has no surface.
#[test]
fn picture_and_layers_need_a_surface() {
    let (mut e, _d) = open();
    let add = |e: &mut Editor, kind, m: Material| {
        e.scene.as_mut().unwrap().add(kind, Default::default(), m)
    };
    let pic = add(
        &mut e,
        ObjectKind::Picture(PictureSpec {
            asset: "0000000000000000-1.png".into(),
            aspect: 1.0,
        }),
        Material::default(),
    );
    let smoke = Material {
        volume: Some(Volume {
            density: 1.0,
            colour: [0.5; 3],
            patchiness: 0.5,
        }),
        texture: Some(crate::scene::material::Texture {
            asset: "00000000000000aa-1.png".into(),
            name: "Bricks".into(),
            mapping: Mapping::Box,
            scale: 1.0,
        }),
        layers: vec![Layer {
            pattern: Pattern::Noise,
            drives: Drive::Colour,
            amount: 1.0,
            scale: 1.0,
            colour: [1.0; 3],
        }],
        ..Material::default()
    };
    let ball = add(&mut e, ObjectKind::Shape(Shape::Sphere), smoke.clone());
    let clouds = add(&mut e, ObjectKind::Shape(Shape::CloudPlane), smoke);
    let try_all = |e: &mut Editor, id| {
        e.selected = Some(id);
        e.material_open = true;
        e.material_sub = None;
        let steps = e.undo.len();
        let before = obj(e, id).material.clone();
        press(e, Control::Sub(MaterialSub::Picture));
        let picture = e.material_sub == Some(MaterialSub::Picture);
        e.material_sub = None;
        let asked = !press(e, Control::TexturePick).is_empty();
        press(e, Control::Sub(MaterialSub::Layers));
        let layers = e.material_sub == Some(MaterialSub::Layers);
        e.material_sub = None;
        (picture, asked, layers, steps, before)
    };
    // A Picture object: Layers… only.
    let (picture, asked, layers, ..) = try_all(&mut e, pic);
    assert!(!picture && !asked && layers);
    // A smoke ball and a cloud plane: neither, and their texture and
    // layer controls change nothing.
    for id in [ball, clouds] {
        let (picture, asked, layers, steps, before) = try_all(&mut e, id);
        assert!(!picture && !asked && !layers, "{id}");
        for c in [
            Control::TextureRemove,
            Control::TextureMapping(Mapping::Sphere),
            Control::LayerAdd,
            Control::LayerRemove(0),
            Control::LayerPattern(0, Pattern::Checker),
            Control::LayerDrive(0, Drive::Bump),
        ] {
            press(&mut e, c);
        }
        for c in [
            Control::TextureScale,
            Control::LayerAmount(0),
            Control::LayerScale(0),
        ] {
            assert_eq!(e.number(c), None, "{c:?}");
            e.set_number(c, 0.5);
        }
        assert_eq!(e.colour_of(ColourFor::Layer(0)), None);
        assert_eq!(obj(&e, id).material, before, "{id}");
        assert_eq!(e.undo.len(), steps, "{id}");
    }
    // The ball without its volume has a surface again.
    e.selected = Some(ball);
    press(&mut e, Control::Sub(MaterialSub::Volume));
    press(&mut e, Control::Volume);
    assert!(obj(&e, ball).material.volume.is_none());
    let (picture, asked, layers, ..) = try_all(&mut e, ball);
    assert!(picture && asked && layers);
}

#[test]
fn slab_and_clouds_add_and_move_only() {
    let (mut e, _d) = open();
    // A slab is water, 2 thick, resting on the ground.
    click(&mut e, Target::Add(AddItem::Shape(Shape::Slab)));
    let o = scene(&e).objects.last().unwrap();
    assert_eq!(
        (o.name.as_str(), o.material.name.as_str()),
        ("Slab", "Water")
    );
    assert_eq!(o.at.size.y, 2.0);
    assert!((o.at.pos.y - 2.01).abs() < 1e-6, "{:?}", o.at.pos);
    let slab = o.id;
    // Clouds: a white cloud volume, 4 thick, 20 up.
    click(&mut e, Target::Add(AddItem::Shape(Shape::CloudPlane)));
    let o = scene(&e).objects.last().unwrap();
    assert_eq!(
        (o.name.as_str(), o.material.name.as_str()),
        ("Clouds", "Cloud")
    );
    let v = o.material.volume.clone().expect("a cloud volume");
    assert_eq!((v.density, v.colour, v.patchiness), (1.0, [1.0; 3], 0.6));
    assert_eq!(o.at.size.y, 4.0);
    assert!((o.at.pos.y - 20.0).abs() < 1e-6, "{:?}", o.at.pos);
    // Its volume can be edited, as a closed shape's.
    assert!(e.volume_editable());
    // Both only move, can't be exported, and have no box.
    for id in [slab, o.id] {
        e.select(Some(id));
        e.set_tool(Some(Tool::Select));
        assert_eq!(e.gizmo_mode(), Some(gizmo::Mode::Move));
        e.set_tool(Some(Tool::Turn));
        assert_eq!(e.gizmo_mode(), None);
        e.set_tool(Some(Tool::Size));
        assert_eq!(e.gizmo_mode(), None);
        assert!(!exports(&obj(&e, id).kind));
        assert_eq!(world_bounds(scene(&e), id), None);
    }
    // The thickness is its Size Y.
    e.select(Some(slab));
    e.set_number(Control::SizeY, 3.5);
    assert_eq!(obj(&e, slab).at.size.y, 3.5);
}

/// A new water slab doesn't touch the Ground: where its floor and the
/// Ground's top met, refracted rays could start under the Ground and take
/// its from-below (`miss`) shading. Seen straight down through it, the
/// floor matches the floor under the same slab lifted well clear.
#[test]
fn new_slab_floor_is_smooth() {
    let (mut e, _d) = open();
    click(&mut e, Target::Add(AddItem::Shape(Shape::Slab)));
    let o = scene(&e).objects.last().unwrap();
    assert!(o.at.pos.y - o.at.size.y > 0.0, "{:?}", o.at);
    // Without its ripples, whose refraction varies the floor by design.
    let mut sc = scene(&e).clone();
    sc.objects.last_mut().unwrap().material.bump = 0.0;
    let mut clear = sc.clone();
    clear.objects.last_mut().unwrap().at.pos.y += 1.0;
    let (t, c) = (
        crate::trace::Tracer::new(&sc, (64, 36)),
        crate::trace::Tracer::new(&clear, (64, 36)),
    );
    let n = 24;
    let mut odd = Vec::new();
    for i in 0..n * n {
        let (x, z) = (4.0 + 0.25 * (i % n) as f32, 4.0 + 0.25 * (i / n) as f32);
        let ray = crate::trace::Ray {
            o: Vec3::new(x, 10.0, z),
            d: Vec3::NEG_Y,
        };
        let (a, b): (f32, f32) = (t.shade(&ray, 0).iter().sum(), c.shade(&ray, 0).iter().sum());
        if (a - b).abs() > 0.05 * b {
            odd.push((x, z, a, b));
        }
    }
    assert!(
        odd.is_empty(),
        "{} of {} off: {:?}",
        odd.len(),
        n * n,
        &odd[..odd.len().min(5)]
    );
}

/// The new scene's sphere with a cube (over its front right, half out of
/// it) grouped: (group, sphere, cube). Nothing is selected.
fn sphere_and_cube(e: &mut Editor) -> (u64, u64, u64) {
    let ball = sphere(e);
    let cube = e.scene.as_mut().unwrap().add(
        ObjectKind::Shape(Shape::Cube),
        crate::scene::Transform {
            pos: Vec3::new(0.9, 1.0, 0.6),
            size: Vec3::splat(0.6),
            ..Default::default()
        },
        crate::scene::presets::preset("Gold").unwrap(),
    );
    e.selected = Some(ball);
    e.also = vec![cube];
    e.group_selection();
    let g = e.selected.unwrap();
    e.selected = None;
    e.also.clear();
    (g, ball, cube)
}

#[test]
fn combine_undo_ungroup_duplicate() {
    use crate::scene::Combine;
    let (mut e, _d) = open();
    let (g, ball, cube) = sphere_and_cube(&mut e);
    e.set_tool(Some(Tool::Select));
    // A chip is one step; undo and redo walk it.
    e.selected = Some(cube);
    let steps = e.undo.len();
    press(&mut e, Control::Combine(Combine::Cuts));
    assert_eq!(obj(&e, cube).combine, Combine::Cuts);
    assert_eq!(e.undo.len(), steps + 1);
    press(&mut e, Control::Combine(Combine::Cuts));
    assert_eq!(e.undo.len(), steps + 1, "no change, no step");
    e.undo();
    assert_eq!(obj(&e, cube).combine, Combine::Normal);
    e.redo();
    assert_eq!(obj(&e, cube).combine, Combine::Cuts);
    e.selected = Some(ball);
    press(&mut e, Control::Combine(Combine::Joins));
    assert_eq!(obj(&e, ball).combine, Combine::Joins);
    // Not for a top-level thing, nor a flat one.
    let top = ground(&e);
    e.selected = Some(top);
    press(&mut e, Control::Combine(Combine::Cuts));
    assert_eq!(obj(&e, top).combine, Combine::Normal);

    // Picking the solid: where the cube cuts the sphere, the click goes
    // into the cavity, onto the cut face (the cube's back, at z = 0): it
    // selects the group; Alt+click the cube.
    let at = scr(&e, Vec3::new(0.5, 1.0, 0.0));
    assert_eq!(e.pick(at), Some(cube));
    e.selected = None;
    e.on(down(at), None);
    up(&mut e, at);
    assert_eq!(e.selected, Some(g));
    let alt = Mods {
        alt: true,
        ..Mods::default()
    };
    e.selected = None;
    e.on(
        Input::Down {
            at,
            button: Button::Primary,
            mods: alt,
        },
        None,
    );
    up(&mut e, at);
    assert_eq!(e.selected, Some(cube));
    // Where the cube sticks out of the sphere it is only a cutter: the
    // click goes through it, to the ground.
    let out = scr(&e, Vec3::new(1.3, 1.0, 1.2));
    assert_eq!(e.pick(out), Some(ground(&e)));
    let t = crate::trace::Tracer::new(scene(&e), (64, 36));
    assert_eq!(
        t.nearest_hit(&e.view.ray_at(out, WIN)).unwrap().0,
        ground(&e)
    );

    // A copy of the group keeps its booleans, so its solid works.
    e.selected = Some(g);
    let before = scene(&e).objects.len();
    e.object_action(g, ObjectAction::Duplicate);
    assert_eq!(scene(&e).objects.len(), before + 3);
    let copy = e.selected.unwrap();
    assert_ne!(copy, g);
    let s = scene(&e);
    let kids: Vec<Combine> = s
        .children(copy)
        .iter()
        .map(|k| s.get(*k).unwrap().combine)
        .collect();
    assert_eq!(kids, vec![Combine::Joins, Combine::Cuts]);
    let plan = crate::trace::csg::Plan::new(s);
    assert!(plan.solid[s.objects.iter().position(|o| o.id == copy).unwrap()]);

    // Ungrouping frees them as Normal things, in the one step.
    let steps = e.undo.len();
    e.ungroup(g);
    assert_eq!(e.undo.len(), steps + 1);
    assert!(scene(&e).get(g).is_none());
    assert_eq!(obj(&e, ball).combine, Combine::Normal);
    assert_eq!(obj(&e, cube).combine, Combine::Normal);
    e.undo();
    assert_eq!(obj(&e, ball).parent, Some(g));
    assert_eq!(obj(&e, cube).combine, Combine::Cuts);
    assert_eq!(obj(&e, ball).combine, Combine::Joins);
}

/// What a 40×30 grid of view rays first hits: (object, distance).
fn hits(e: &Editor) -> Vec<Option<(u64, f32)>> {
    let t = crate::trace::Tracer::new(scene(e), (64, 36));
    (0..30)
        .flat_map(|j| (0..40).map(move |i| (i, j)))
        .map(|(i, j)| {
            let at = (
                WIN.0 * (i as f32 + 0.5) / 40.0,
                WIN.1 * (j as f32 + 0.5) / 30.0,
            );
            t.nearest_hit(&e.view.ray_at(at, WIN))
        })
        .collect()
}

fn same_hits(a: &[Option<(u64, f32)>], b: &[Option<(u64, f32)>]) {
    for (k, (x, y)) in a.iter().zip(b).enumerate() {
        match (x, y) {
            (Some((i, s)), Some((j, t))) => {
                assert_eq!(i, j, "ray {k}");
                assert!((s - t).abs() < 1e-3, "ray {k}: {s} vs {t}");
            }
            _ => assert_eq!(x.is_some(), y.is_some(), "ray {k}"),
        }
    }
}

/// Grouping things inside a solid keeps the solid's shape (R80): two
/// cutters become one cutting sub-group of joined parts; overlaps stay
/// overlaps. Pulled out of different groups, they're Normal.
#[test]
fn grouping_in_a_solid_keeps_its_shape() {
    use crate::scene::Combine;
    let (mut e, _d) = open();
    let (g, ball, cube) = sphere_and_cube(&mut e);
    let s = e.scene.as_mut().unwrap();
    let cube2 = s.add(
        ObjectKind::Shape(Shape::Cube),
        crate::scene::Transform {
            pos: Vec3::new(-0.8, 1.3, 0.7),
            size: Vec3::splat(0.5),
            ..Default::default()
        },
        crate::scene::presets::preset("Gold").unwrap(),
    );
    let w = s.world_matrix(g).inverse();
    let o = s.get_mut(cube2).unwrap();
    o.at.pos = w.transform_point3(o.at.pos);
    o.parent = Some(g);
    for (id, c) in [
        (ball, Combine::Joins),
        (cube, Combine::Cuts),
        (cube2, Combine::Cuts),
    ] {
        s.get_mut(id).unwrap().combine = c;
    }
    let before = hits(&e);
    assert!(
        before.iter().flatten().any(|(id, _)| *id == cube2),
        "a cavity shows"
    );
    e.selected = Some(cube);
    e.also = vec![cube2];
    e.group_selection();
    let h = e.selected.unwrap();
    assert_eq!(obj(&e, h).parent, Some(g));
    assert_eq!(obj(&e, h).combine, Combine::Cuts);
    assert_eq!(obj(&e, cube).combine, Combine::Joins);
    assert_eq!(obj(&e, cube2).combine, Combine::Joins);
    same_hits(&before, &hits(&e));
    // Overlaps: grouped, they and their sub-group keep the overlap.
    e.undo();
    let s = e.scene.as_mut().unwrap();
    for id in [cube, cube2] {
        s.get_mut(id).unwrap().combine = Combine::KeepsOverlap;
    }
    // cube2 over the cube's corner, so all three overlap.
    let w = s.world_matrix(g).inverse();
    s.get_mut(cube2).unwrap().at.pos = w.transform_point3(Vec3::new(0.6, 1.2, 0.5));
    let before = hits(&e);
    assert!(before.iter().flatten().any(|(id, _)| *id == ball));
    e.selected = Some(cube);
    e.also = vec![cube2];
    e.group_selection();
    let h = e.selected.unwrap();
    assert_eq!(obj(&e, h).combine, Combine::KeepsOverlap);
    assert_eq!(obj(&e, cube).combine, Combine::KeepsOverlap);
    assert_eq!(obj(&e, cube2).combine, Combine::KeepsOverlap);
    same_hits(&before, &hits(&e));
    // Mixed parts: left as they are.
    e.undo();
    e.scene.as_mut().unwrap().get_mut(cube2).unwrap().combine = Combine::Cuts;
    e.selected = Some(cube);
    e.also = vec![cube2];
    e.group_selection();
    let h = e.selected.unwrap();
    assert_eq!(obj(&e, h).combine, Combine::Normal);
    assert_eq!(obj(&e, cube).combine, Combine::KeepsOverlap);
    assert_eq!(obj(&e, cube2).combine, Combine::Cuts);
    // From different groups: out of both, Normal, as ungrouping does.
    e.undo();
    let s = e.scene.as_mut().unwrap();
    let other = s.add(ObjectKind::Group, Default::default(), Material::default());
    let o = s.get_mut(cube2).unwrap();
    o.at.pos = Vec3::new(-0.8, 1.3, 0.7);
    o.parent = Some(other);
    e.selected = Some(cube);
    e.also = vec![cube2];
    e.group_selection();
    let h = e.selected.unwrap();
    assert_eq!(obj(&e, h).parent, None);
    assert_eq!(obj(&e, h).combine, Combine::Normal);
    assert_eq!(obj(&e, cube).combine, Combine::Normal);
    assert_eq!(obj(&e, cube2).combine, Combine::Normal);
}

/// A blob is added resting on the ground by its surface, in Plastic; its
/// Strength is 0.1..2, one undo step; picking a fused set picks the blob
/// under the pointer.
#[test]
fn blob_added_strength_and_picked() {
    let (mut e, _d) = open();
    click(
        &mut e,
        Target::Add(AddItem::Shape(Shape::Blob { strength: 1.0 })),
    );
    let o = scene(&e).objects.last().unwrap();
    let (a, pos) = (o.id, o.at.pos);
    assert_eq!(o.kind, ObjectKind::Shape(Shape::Blob { strength: 1.0 }));
    assert_eq!(o.material.name, "Plastic");
    assert!((pos.y - 0.5f32.sqrt()).abs() < 1e-4, "{pos}");
    assert_eq!(e.selected, Some(a));
    assert_eq!(e.number(Control::BlobStrength), Some(1.0));
    e.set_number(Control::BlobStrength, 5.0);
    assert_eq!(e.number(Control::BlobStrength), Some(2.0));
    e.set_number(Control::BlobStrength, 0.0);
    assert_eq!(e.number(Control::BlobStrength), Some(0.1));
    e.undo();
    assert_eq!(e.number(Control::BlobStrength), Some(2.0));
    e.undo();
    assert_eq!(e.number(Control::BlobStrength), Some(1.0));
    e.selected = Some(sphere(&e));
    assert_eq!(e.number(Control::BlobStrength), None, "a sphere has none");
    // Out from behind the sphere, a second blob beside it: one surface,
    // but each picks itself.
    let pos = Vec3::new(-2.5, pos.y, 1.0);
    e.scene.as_mut().unwrap().get_mut(a).unwrap().at.pos = pos;
    let b = e.scene.as_mut().unwrap().add(
        ObjectKind::Shape(Shape::Blob { strength: 1.0 }),
        crate::scene::Transform {
            pos: pos + Vec3::new(1.2, 0.0, 0.0),
            ..Default::default()
        },
        crate::scene::presets::preset("Plastic").unwrap(),
    );
    assert_eq!(e.pick(scr(&e, pos + Vec3::new(1.4, 0.0, 0.0))), Some(b));
    assert_eq!(e.pick(scr(&e, pos - Vec3::new(0.3, 0.0, 0.0))), Some(a));
    // In a solid too: the blob, not the set's first.
    let g = e.scene.as_mut().unwrap().add(
        ObjectKind::Group,
        Default::default(),
        crate::scene::presets::preset("Plastic").unwrap(),
    );
    for k in [a, b] {
        let o = e.scene.as_mut().unwrap().get_mut(k).unwrap();
        o.parent = Some(g);
        o.combine = crate::scene::Combine::Joins;
    }
    assert_eq!(e.pick(scr(&e, pos + Vec3::new(1.4, 0.0, 0.0))), Some(b));
}

/// Combine on any blob of a fused set is the set's (R79): it is written
/// to every blob in the set, as one undo step.
#[test]
fn combine_on_a_blob_is_its_sets() {
    use crate::scene::Combine;
    let (mut e, _d) = open();
    let s = e.scene.as_mut().unwrap();
    let blob = |s: &mut crate::scene::Scene, x: f32| {
        s.add(
            ObjectKind::Shape(Shape::Blob { strength: 1.0 }),
            crate::scene::Transform {
                pos: Vec3::new(x, 1.0, 0.0),
                ..Default::default()
            },
            crate::scene::presets::preset("Plastic").unwrap(),
        )
    };
    let (a, b) = (blob(s, 0.0), blob(s, 0.8));
    let cube = s.add(
        ObjectKind::Shape(Shape::Cube),
        Default::default(),
        crate::scene::presets::preset("Gold").unwrap(),
    );
    e.select_all(&[a, b, cube]);
    e.group_selection();
    e.selected = Some(b);
    e.also.clear();
    let steps = e.undo.len();
    press(&mut e, Control::Combine(Combine::Cuts));
    assert_eq!(obj(&e, a).combine, Combine::Cuts);
    assert_eq!(obj(&e, b).combine, Combine::Cuts);
    assert_eq!(obj(&e, cube).combine, Combine::Normal);
    assert_eq!(e.undo.len(), steps + 1, "one step");
    let s = scene(&e);
    let first = s.layout().index(a).unwrap();
    assert_eq!(crate::trace::csg::Plan::new(s).role[first], Combine::Cuts);
    e.undo();
    assert_eq!(obj(&e, a).combine, Combine::Normal);
    assert_eq!(obj(&e, b).combine, Combine::Normal);
}

/// A rock is added resting on the ground in the Rock preset; its rows
/// are held to their ranges, and each change (and New rock) is one undo
/// step; the mesh is cached by its spec and can be a CSG member.
#[test]
fn rock_added_edited_and_new() {
    use crate::scene::RockSpec;
    let (mut e, _d) = open();
    crate::io::assets::test_dir();
    click(&mut e, Target::Add(AddItem::Rock));
    let o = scene(&e).objects.last().unwrap();
    let id = o.id;
    assert_eq!(o.kind, ObjectKind::Rock(RockSpec::default()));
    assert_eq!(o.material.name, "Rock");
    // Rests by the bottom of its mesh.
    let (lo, _) = crate::geom::rock::rock_mesh(&RockSpec::default())
        .pos
        .iter()
        .fold((Vec3::MAX, Vec3::MIN), |(l, h), p| (l.min(*p), h.max(*p)));
    assert!((o.at.pos.y + lo.y).abs() < 1e-3, "{} {lo}", o.at.pos);
    assert_eq!(e.number(Control::RockSeed), Some(1.0));
    assert_eq!(e.number(Control::RockRoughness), Some(0.6));
    assert_eq!(e.number(Control::RockSharpness), Some(0.4));
    e.set_number(Control::RockSeed, 20_000.0);
    assert_eq!(e.number(Control::RockSeed), Some(9999.0));
    e.set_number(Control::RockRoughness, 2.0);
    assert_eq!(e.number(Control::RockRoughness), Some(1.0));
    e.undo();
    assert_eq!(e.number(Control::RockRoughness), Some(0.6));
    e.undo();
    assert_eq!(e.number(Control::RockSeed), Some(1.0));
    // New rock: a fresh seed in range, one undo step.
    press(&mut e, Control::NewRock);
    let s1 = e.number(Control::RockSeed).unwrap();
    assert!(s1 != 1.0 && (0.0..=9999.0).contains(&s1));
    e.undo();
    assert_eq!(e.number(Control::RockSeed), Some(1.0));
    // An injected seed.
    e.redo();
    e.new_rock_with(77);
    assert_eq!(e.number(Control::RockSeed), Some(77.0));
    e.undo();
    assert_eq!(e.number(Control::RockSeed), Some(s1));
    // Cached by spec: the same spec is the same geometry.
    let k = scene(&e).get(id).unwrap().kind.clone();
    let (a, b) = (
        crate::geom::geom_of(&k).unwrap(),
        crate::geom::geom_of(&k).unwrap(),
    );
    match (a, b) {
        (crate::geom::Geom::Mesh(a), crate::geom::Geom::Mesh(b)) => {
            assert!(std::sync::Arc::ptr_eq(&a, &b));
            assert!(a.mesh.tri.len() <= 5_120 && a.mesh.pos.len() < 20_000);
        }
        _ => panic!("a rock is a mesh"),
    }
    // A closed body, so it can take part in a group's solid.
    assert!(k.can_combine());
}

/// A tree is added standing on the ground, bark Wood and leaves darkened
/// Grass; its rows are held to their ranges, each change (and New tree)
/// is one undo step; Bark and Leaves edit their own materials; the mesh
/// is cached by spec and can be a CSG member.
#[test]
fn tree_added_edited_and_new() {
    use crate::scene::{TreeKind, TreeSpec};
    let (mut e, _d) = open();
    crate::io::assets::test_dir();
    click(&mut e, Target::Add(AddItem::Tree));
    let o = scene(&e).objects.last().unwrap();
    let id = o.id;
    assert_eq!(o.kind, ObjectKind::Tree(TreeSpec::default()));
    assert_eq!(o.material.name, "Wood");
    assert!(
        o.at.pos.y.abs() < 1e-3,
        "stands on the ground: {}",
        o.at.pos
    );
    assert_eq!(e.number(Control::TreeSeed), Some(1.0));
    assert_eq!(e.number(Control::TreeHeight), Some(6.0));
    assert_eq!(e.number(Control::TreeBranches), Some(3.0));
    e.set_number(Control::TreeBranches, 9.0);
    assert_eq!(e.number(Control::TreeBranches), Some(4.0));
    e.set_number(Control::TreeLeafDensity, 2.0);
    assert_eq!(e.number(Control::TreeLeafDensity), Some(1.0));
    e.set_number(Control::TreeHeight, 8.0);
    assert_eq!(e.number(Control::TreeHeight), Some(8.0));
    e.set_number(Control::TreeTrunk, 0.5);
    e.set_number(Control::TreeLeafSize, 1.5);
    assert_eq!(e.number(Control::TreeLeafSize), Some(1.5));
    press(&mut e, Control::TreeKind(TreeKind::Palm));
    let tree = |e: &Editor| match &scene(e).get(id).unwrap().kind {
        ObjectKind::Tree(t) => t.clone(),
        _ => panic!("a tree"),
    };
    assert_eq!(tree(&e).kind, TreeKind::Palm);
    assert_eq!(tree(&e).trunk, 0.5);
    for _ in 0..6 {
        e.undo();
    }
    assert_eq!(tree(&e), TreeSpec::default());
    // New tree: a fresh seed, one undo step; an injected one.
    press(&mut e, Control::NewTree);
    let s1 = e.number(Control::TreeSeed).unwrap();
    assert!(s1 != 1.0 && (0.0..=9999.0).contains(&s1));
    e.undo();
    assert_eq!(e.number(Control::TreeSeed), Some(1.0));
    e.new_tree_with(77);
    assert_eq!(e.number(Control::TreeSeed), Some(77.0));
    e.undo();
    // Bark edits the object's material, Leaves the tree's leaves.
    press(&mut e, Control::Look(MaterialFor::Leaves));
    assert!(e.material_open && e.material_for == MaterialFor::Leaves);
    assert_eq!(e.edited_material(), Some(&TreeSpec::default().leaves));
    e.set_number(Control::Gloss, 80.0);
    assert_eq!(tree(&e).leaves.gloss, 0.8);
    assert_ne!(scene(&e).get(id).unwrap().material.gloss, 0.8);
    press(&mut e, Control::Look(MaterialFor::Bark));
    e.set_number(Control::Gloss, 10.0);
    assert_eq!(scene(&e).get(id).unwrap().material.gloss, 0.1);
    assert_eq!(tree(&e).leaves.gloss, 0.8);
    // A swatch for a part the selection lacks does nothing.
    e.material_open = false;
    let ball = scene(&e).objects[0].id;
    e.selected = Some(ball);
    press(&mut e, Control::Look(MaterialFor::Leaves));
    assert!(!e.material_open);
    // Cached by spec, a closed body for booleans.
    let k = scene(&e).get(id).unwrap().kind.clone();
    match (
        crate::geom::geom_of(&k).unwrap(),
        crate::geom::geom_of(&k).unwrap(),
    ) {
        (crate::geom::Geom::Mesh(a), crate::geom::Geom::Mesh(b)) => {
            assert!(std::sync::Arc::ptr_eq(&a, &b));
            assert_eq!(a.mesh.tag.len(), a.mesh.tri.len());
        }
        _ => panic!("a tree is a mesh"),
    }
    assert!(k.can_combine());
}

/// The new scene's sphere and a cube beside it, both top level, each its
/// own bead: (sphere, cube).
fn two_beads(e: &mut Editor) -> (u64, u64) {
    let ball = sphere(e);
    let cube = e.scene.as_mut().unwrap().add(
        ObjectKind::Shape(Shape::Cube),
        crate::scene::Transform {
            pos: Vec3::new(2.0, 0.5, 0.0),
            ..Default::default()
        },
        crate::scene::presets::preset("Gold").unwrap(),
    );
    (ball, cube)
}

/// Press on bead `from`, move to `to`'s spot (`over` under the pointer)
/// and let go there.
fn drag_bead(e: &mut Editor, from: u64, over: Option<Target>) -> Vec<Effect> {
    e.on(down((10.0, 10.0)), Some(Target::Object(from)));
    e.on(Input::Move { at: (60.0, 40.0) }, over);
    e.on(
        Input::Up {
            at: (60.0, 40.0),
            button: Button::Primary,
        },
        over,
    )
}

/// Dragging one object bead onto another groups the two, as Ctrl+G on
/// them would: one undo step, and undo puts the scene back.
#[test]
fn drag_bead_onto_another_groups() {
    let (mut e, _d) = open();
    let (a, b) = two_beads(&mut e);
    let before = scene(&e).clone();
    let steps = e.undo.len();
    drag_bead(&mut e, a, Some(Target::Object(b)));
    let g = obj(&e, a).parent.expect("grouped");
    assert_eq!(obj(&e, b).parent, Some(g));
    assert_eq!(obj(&e, g).kind, ObjectKind::Group);
    assert_eq!(e.selected, Some(g), "the new group is selected, as Ctrl+G");
    assert_eq!(e.undo.len(), steps + 1, "one step");
    assert!(!e.busy());
    for id in [a, b] {
        assert!(near_m(scene(&e).world_matrix(id), before.world_matrix(id)));
    }
    // The same result as Ctrl+G on {A, B}.
    let (mut by_keys, _d2) = open();
    assert_eq!(two_beads(&mut by_keys), (a, b));
    by_keys.select_all(&[a, b]);
    by_keys.group_selection();
    assert_eq!(scene(&e).objects, scene(&by_keys).objects);
    e.undo();
    assert_eq!(scene(&e), &before);
}

/// Let go anywhere but another bead: the drag is dropped, nothing changes.
#[test]
fn drag_bead_dropped_elsewhere_does_nothing() {
    let (mut e, _d) = open();
    let (a, b) = two_beads(&mut e);
    let before = scene(&e).clone();
    let steps = e.undo.len();
    for over in [None, Some(Target::Backing), Some(Target::SceneBead)] {
        drag_bead(&mut e, a, over);
        assert_eq!(scene(&e), &before, "{over:?}");
        assert_eq!(e.undo.len(), steps);
        assert!(!e.busy());
    }
    // A drag that ended elsewhere doesn't group on a later release.
    e.on(down((10.0, 10.0)), Some(Target::Object(a)));
    e.on(
        Input::Up {
            at: (60.0, 40.0),
            button: Button::Primary,
        },
        None,
    );
    e.on(
        Input::Up {
            at: (60.0, 40.0),
            button: Button::Primary,
        },
        Some(Target::Object(b)),
    );
    assert_eq!(scene(&e), &before);
}

/// A bead dragged back onto itself is a click: it is selected, nothing
/// is grouped.
#[test]
fn drag_bead_onto_itself_is_a_click() {
    let (mut e, _d) = open();
    let (a, b) = two_beads(&mut e);
    e.selected = Some(b);
    let before = scene(&e).clone();
    let steps = e.undo.len();
    drag_bead(&mut e, a, Some(Target::Object(a)));
    assert_eq!(e.selected, Some(a));
    assert!(e.also.is_empty());
    assert_eq!(scene(&e), &before);
    assert_eq!(e.undo.len(), steps);
    assert!(!e.busy());
    // The bead drag, while held, is known (for its ghost).
    e.on(down((10.0, 10.0)), Some(Target::Object(b)));
    assert_eq!(e.bead_drag(), Some((b, (10.0, 10.0))));
    up(&mut e, (10.0, 10.0));
    assert_eq!(e.bead_drag(), None);
}
