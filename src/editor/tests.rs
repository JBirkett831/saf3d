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
            "Ground",
            "Water",
            "Light",
            "Text",
            "Logo…",
            "Picture…"
        ]
    );
    let menu: Vec<_> = ObjectAction::MENU.iter().map(|a| a.label(true)).collect();
    assert_eq!(
        menu,
        [
            "Duplicate",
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
        .replace("\"version\": 3", "\"version\": 4");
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
        Geom::Prim(_) => panic!("a primitive"),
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
}

#[test]
fn object_menus_by_kind() {
    let (e, _d) = open();
    let s = scene(&e);
    let labels = |id| -> Vec<&str> {
        let o = s.get(id).unwrap();
        ObjectAction::menu(&o.kind)
            .into_iter()
            .map(|a| a.label(true))
            .collect()
    };
    assert_eq!(
        labels(sphere(&e)),
        [
            "Duplicate",
            "Rename",
            "Hide",
            "Edit material",
            "Export…",
            "Delete"
        ]
    );
    assert_eq!(
        labels(ground(&e)),
        ["Duplicate", "Rename", "Hide", "Edit material", "Delete"]
    );
    let light = ObjectKind::Light(crate::scene::PointLight {
        colour: [1.0; 3],
        strength: 1.0,
        range: 5.0,
    });
    let l: Vec<_> = ObjectAction::menu(&light)
        .into_iter()
        .map(|a| a.label(true))
        .collect();
    assert_eq!(l, ["Duplicate", "Rename", "Hide", "Delete"]);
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
        "A picture or logo this scene uses is missing. \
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
    e.stroke = Some(TerrainStroke {
        id,
        heights: crate::terrain::Heights::flat(4, 0.5),
    });
    let (lid, h) = e.live_terrain().unwrap();
    assert_eq!((lid, h.res), (id, 4));
}
