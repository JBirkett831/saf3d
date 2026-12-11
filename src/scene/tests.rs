use super::*;
use glam::Vec3;

fn near(a: Vec3, b: Vec3) -> bool {
    (a - b).abs().max_element() < 1e-4
}

#[test]
fn json_round_trip() {
    let s = new_scene();
    assert_eq!(Scene::from_json(&s.to_json()).unwrap(), s);
}

#[test]
fn newer_version_refused() {
    let mut s = new_scene();
    s.version = 4;
    assert!(matches!(
        Scene::from_json(&s.to_json()),
        Err(SceneError::NewerVersion(4))
    ));
}

#[test]
fn damaged_json_refused() {
    assert!(matches!(
        Scene::from_json("{nope"),
        Err(SceneError::Damaged(_))
    ));
    assert!(matches!(
        Scene::from_json("{\"version\":1}"),
        Err(SceneError::Damaged(_))
    ));
}

#[test]
fn transform_matrix_inverse_identity() {
    let t = Transform {
        pos: Vec3::new(1.0, 2.0, 3.0),
        turn: Vec3::new(30.0, 40.0, 50.0),
        size: Vec3::new(2.0, 0.5, 3.0),
    };
    let m = t.matrix() * t.inverse();
    assert!(m.abs_diff_eq(glam::Mat4::IDENTITY, 1e-4));
}

#[test]
fn tiny_and_negative_scale_stay_invertible() {
    let mut t = Transform::default();
    t.set_size(Vec3::new(0.0, -2.0, 1e-9));
    assert_eq!(t.size, Vec3::new(0.001, -2.0, 0.001));
    assert!((t.matrix() * t.inverse()).abs_diff_eq(glam::Mat4::IDENTITY, 1e-3));
}

#[test]
fn turn_order_y_then_x_then_z() {
    // Y first: +x -> -z; then X by 90: -z -> +y.
    let t = Transform {
        turn: Vec3::new(90.0, 90.0, 0.0),
        ..Transform::default()
    };
    assert!(near(t.matrix().transform_vector3(Vec3::X), Vec3::Y));
    // Z last: turn (0,0,90) sends +x to +y; with Y 90 first +x -> -z, Z leaves it.
    let t = Transform {
        turn: Vec3::new(0.0, 90.0, 90.0),
        ..Transform::default()
    };
    assert!(near(t.matrix().transform_vector3(Vec3::X), -Vec3::Z));
}

#[test]
fn ids_unique_after_remove_and_add() {
    let mut s = new_scene();
    let a = s.add(
        ObjectKind::Shape(Shape::Cube),
        Transform::default(),
        presets::preset("Wood").unwrap(),
    );
    s.remove(a);
    let b = s.add(
        ObjectKind::Shape(Shape::Cube),
        Transform::default(),
        presets::preset("Wood").unwrap(),
    );
    assert_ne!(a, b);
    let mut ids: Vec<u64> = s.objects.iter().map(|o| o.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), s.objects.len());
    // ids stay unique after a reload too
    let mut r = Scene::from_json(&s.to_json()).unwrap();
    let c = r.add(
        ObjectKind::Shape(Shape::Cone),
        Transform::default(),
        presets::preset("Rock").unwrap(),
    );
    assert!(r.objects.iter().filter(|o| o.id == c).count() == 1);
}

#[test]
fn next_id_recovers_when_missing_from_file() {
    let s = new_scene();
    let mut v: serde_json::Value = serde_json::from_str(&s.to_json()).unwrap();
    v.as_object_mut().unwrap().remove("next_id");
    let mut r = Scene::from_json(&v.to_string()).unwrap();
    let c = r.add(
        ObjectKind::Shape(Shape::Cone),
        Transform::default(),
        presets::preset("Rock").unwrap(),
    );
    assert_eq!(r.objects.iter().filter(|o| o.id == c).count(), 1);
}

#[test]
fn duplicate_names_copy_and_offsets() {
    let mut s = new_scene();
    let sphere = s.objects[1].id;
    let d = s.duplicate(sphere).unwrap();
    let o = s.get(d).unwrap();
    assert_eq!(o.name, "Sphere copy");
    assert_eq!(o.at.pos, Vec3::new(1.0, 1.0, 0.0));
    assert_ne!(d, sphere);
    assert!(s.duplicate(9999).is_none());
}

#[test]
fn camera_look_at_forward_points_at_target() {
    let c = Camera::look_at(Vec3::new(3.0, 2.0, 1.0), Vec3::new(-2.0, 0.5, -4.0), 50.0);
    let want = (Vec3::new(-2.0, 0.5, -4.0) - Vec3::new(3.0, 2.0, 1.0)).normalize();
    assert!(near(c.forward(), want));
    let d = new_scene().camera;
    assert!(d.yaw.abs() < 1e-3);
    assert!(near(d.forward().normalize(), d.forward()));
    let (r, u, f) = d.ray_basis(2.0);
    let t = (d.fov.to_radians() / 2.0).tan();
    assert!((r.length() - t * 2.0).abs() < 1e-4);
    assert!((u.length() - t).abs() < 1e-4);
    assert!(r.dot(u).abs() < 1e-5 && r.dot(f).abs() < 1e-5);
    assert!(u.y > 0.0 && r.x > 0.0);
}

#[test]
fn quality_samples() {
    assert_eq!(Quality::Draft.samples(), 1);
    assert_eq!(Quality::Good.samples(), 4);
    assert_eq!(Quality::Best.samples(), 16);
}

#[test]
fn srgb_hex_converts_to_linear() {
    assert_eq!(material::srgb_hex(0x000000), [0.0; 3]);
    assert_eq!(material::srgb_hex(0xffffff), [1.0; 3]);
    let g = material::srgb_hex(0x808080)[0];
    assert!((g - 0.2158).abs() < 1e-3);
}

#[test]
fn presets_all_named_in_order() {
    let names: Vec<String> = presets::builtin_presets()
        .into_iter()
        .map(|m| m.name)
        .collect();
    assert_eq!(
        names,
        [
            "Chrome", "Gold", "Brass", "Copper", "Glass", "Water", "Ice", "Marble", "Wood",
            "Plastic", "Rubber", "Rock", "Sand", "Snow", "Grass", "Checker"
        ]
    );
    let w = presets::preset("Water").unwrap();
    assert_eq!((w.mirror, w.clear, w.bend, w.bump), (0.2, 0.9, 1.33, 0.15));
    assert_eq!(w.pattern, Pattern::Noise);
    assert!(presets::preset("Chrome").unwrap().metal);
    assert!(!presets::preset("Glass").unwrap().metal);
    assert!(presets::preset("nope").is_none());
}

#[test]
fn v1_scene_loads_and_is_written_back_as_v3() {
    let s = Scene::from_json(include_str!("../../tests/data/v1.json")).unwrap();
    assert_eq!(s.version, 3);
    assert_eq!(s.objects.len(), 2);
    assert!(s.to_json().contains("\"version\": 3"));
}

#[test]
fn v2_scene_upgrades_to_v3() {
    let json = new_scene()
        .to_json()
        .replace("\"version\": 3", "\"version\": 2");
    let s = Scene::from_json(&json).unwrap();
    assert_eq!(s.version, 3);
    assert!(s.to_json().contains("\"version\": 3"));
}

#[test]
fn v4_is_newer() {
    let json = new_scene()
        .to_json()
        .replace("\"version\": 3", "\"version\": 4");
    assert_eq!(Scene::from_json(&json), Err(SceneError::NewerVersion(4)));
}

#[test]
fn terrain_round_trip() {
    let mut s = new_scene();
    let spec = TerrainSpec {
        heights: "0123456789abcdef-12.png".into(),
        res: 512,
        style: Style::Dunes,
        roughness: 0.3,
        seed: 77,
        brush: Brush::Flatten,
        brush_size: 0.2,
        strength: 0.4,
        erosion: 0.6,
        look: TerrainLook::default(),
    };
    let id = s.add(
        ObjectKind::Terrain(spec),
        Transform::default(),
        Material::default(),
    );
    assert_eq!(s.get(id).unwrap().name, "Terrain");
    assert!(s.get(id).unwrap().kind.is_body());
    assert_eq!(Scene::from_json(&s.to_json()).unwrap(), s);
}

#[test]
fn terrain_look_defaults_and_bands() {
    let l = TerrainLook::default();
    assert_eq!(
        (
            l.flats.name.as_str(),
            l.cliffs.name.as_str(),
            l.peaks.name.as_str()
        ),
        ("Grass", "Rock", "Snow")
    );
    assert_eq!((l.cliff_slope, l.snow_line), (60.0, 0.75));
    assert_eq!(band_weights(0.2, 0.0, &l), (0.0, 0.0));
    assert_eq!(band_weights(0.2, 70.0, &l), (1.0, 0.0));
    assert_eq!(band_weights(0.95, 0.0, &l), (0.0, 1.0));
    // Steep high ground is cliff, not snow.
    assert_eq!(band_weights(0.95, 70.0, &l), (1.0, 0.0));
    let (wc, wp) = band_weights(0.75, 60.0, &l);
    assert!((wc - 0.5).abs() < 1e-6 && (wp - 0.25).abs() < 1e-6);
    assert_eq!(l.material_at(0.2, 0.0), l.flats);
    assert_eq!(l.material_at(0.2, 70.0), l.cliffs);
    assert_eq!(l.material_at(0.95, 0.0), l.peaks);
}

#[test]
fn mix_lerps_numbers_and_switches_pattern() {
    let a = Material {
        colour: [0.0, 0.2, 1.0],
        gloss: 0.0,
        shine: 10.0,
        pattern: Pattern::None,
        metal: false,
        ..Material::default()
    };
    let b = Material {
        name: "B".into(),
        colour: [1.0, 0.2, 0.0],
        gloss: 1.0,
        shine: 30.0,
        pattern: Pattern::Marble,
        metal: true,
        ..Material::default()
    };
    assert_eq!(a.mix(&b, 0.0), a);
    assert_eq!(a.mix(&b, 1.0), b);
    let m = a.mix(&b, 0.25);
    assert_eq!(m.colour, [0.25, 0.2, 0.75]);
    assert_eq!((m.gloss, m.shine), (0.25, 15.0));
    assert_eq!((m.pattern, m.metal), (Pattern::None, false));
    let m = a.mix(&b, 0.5);
    assert_eq!((m.pattern, m.metal), (Pattern::Marble, true));
}

#[test]
fn text_logo_picture_round_trip() {
    let mut s = new_scene();
    let m = presets::preset("Gold").unwrap();
    let t = TextSpec {
        text: "Hi\nthere".into(),
        font: "Inter".into(),
        italic: true,
        align: Align::Right,
        ..TextSpec::default()
    };
    let logo = LogoSpec {
        asset: "0123456789abcdef-10.svg".into(),
        depth: 0.5,
        front: Bevel {
            style: BevelStyle::Chisel,
            size: 0.1,
        },
        back: Bevel {
            style: BevelStyle::Step,
            size: 0.02,
        },
    };
    let pic = PictureSpec {
        asset: "0123456789abcdef-11.png".into(),
        aspect: 1.5,
    };
    for k in [
        ObjectKind::Text(t),
        ObjectKind::Logo(logo),
        ObjectKind::Picture(pic),
    ] {
        s.add(k, Transform::default(), m.clone());
    }
    assert_eq!(Scene::from_json(&s.to_json()).unwrap(), s);
    let names: Vec<_> = s.objects.iter().skip(2).map(|o| o.name.as_str()).collect();
    assert_eq!(names, ["Text", "Logo", "Picture"]);
}

#[test]
fn text_defaults() {
    let t = TextSpec::default();
    assert_eq!(t.text, "Text");
    assert_eq!(t.font, "");
    assert!(t.bold && !t.italic);
    assert_eq!(t.depth, 0.3);
    assert_eq!(
        t.front,
        Bevel {
            style: BevelStyle::Round,
            size: 0.04
        }
    );
    assert_eq!(
        t.back,
        Bevel {
            style: BevelStyle::Flat,
            size: 0.0
        }
    );
    assert_eq!((t.spacing, t.line_spacing), (0.0, 1.0));
    assert_eq!(t.align, Align::Center);
    assert_eq!(
        BEVEL_STYLES,
        [
            BevelStyle::Flat,
            BevelStyle::Round,
            BevelStyle::Chisel,
            BevelStyle::Step
        ]
    );
}

#[test]
fn is_body_excludes_lights_only() {
    let light = ObjectKind::Light(PointLight {
        colour: [1.0; 3],
        strength: 1.0,
        range: 1.0,
    });
    assert!(!light.is_body());
    assert!(ObjectKind::Shape(Shape::Ground).is_body());
    assert!(ObjectKind::Text(TextSpec::default()).is_body());
    assert!(
        ObjectKind::Picture(PictureSpec {
            asset: String::new(),
            aspect: 1.0
        })
        .is_body()
    );
}
