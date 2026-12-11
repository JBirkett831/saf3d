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
    s.version = 7;
    assert!(matches!(
        Scene::from_json(&s.to_json()),
        Err(SceneError::NewerVersion(7))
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
fn v1_scene_loads_and_is_written_back_as_v6() {
    let s = Scene::from_json(include_str!("../../tests/data/v1.json")).unwrap();
    assert_eq!(s.version, 6);
    assert_eq!(s.objects.len(), 2);
    assert!(s.to_json().contains("\"version\": 6"));
}

#[test]
fn v2_to_v5_scenes_upgrade_to_v6() {
    for old in ["2", "3", "4", "5"] {
        let json = new_scene()
            .to_json()
            .replace("\"version\": 6", &format!("\"version\": {old}"));
        let s = Scene::from_json(&json).unwrap();
        assert_eq!(s.version, 6);
        assert!(s.to_json().contains("\"version\": 6"));
    }
}

#[test]
fn v7_is_newer() {
    let json = new_scene()
        .to_json()
        .replace("\"version\": 6", "\"version\": 7");
    assert_eq!(Scene::from_json(&json), Err(SceneError::NewerVersion(7)));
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
        symmetric: false,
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
    let light = ObjectKind::Light(Lamp::point([1.0; 3], 1.0, 1.0));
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

#[test]
fn v3_with_light_loads_as_point_lamp() {
    // Written by stage 3 (main b592e85): a light as `PointLight`.
    let s = Scene::from_json(include_str!("../../tests/data/v3-light.json")).unwrap();
    assert_eq!(s.version, 6);
    let o = s.objects.last().unwrap();
    assert_eq!(
        o.kind,
        ObjectKind::Light(Lamp::point([1.0, 0.5, 0.25], 2.0, 8.0))
    );
    assert_eq!(o.parent, None);
    assert_eq!(s.effects, Effects::default());
    assert_eq!(s.sky, Sky::default());
    assert_eq!(s.objects[1].material.blur, 0.0);
}

#[test]
fn v4_round_trip_all_new_fields() {
    let mut s = new_scene();
    let g = s.add(ObjectKind::Group, Transform::default(), Material::default());
    assert_eq!(s.get(g).unwrap().name, "Group");
    assert!(!s.get(g).unwrap().kind.is_body());
    s.objects[1].parent = Some(g);
    s.objects[1].material.blur = 0.4;
    for shape in [
        LampShape::Point,
        LampShape::SPOT,
        LampShape::Square {
            cone: 30.0,
            softness: 0.5,
        },
        LampShape::Area {
            width: 2.0,
            height: 0.5,
        },
    ] {
        s.add(
            ObjectKind::Light(Lamp {
                shape,
                shadow_softness: 0.3,
                gel: Some(Gel {
                    pattern: Pattern::Clouds,
                    scale: 2.0,
                }),
                ..Lamp::default()
            }),
            Transform::default(),
            Material::default(),
        );
    }
    let m = s.add(
        ObjectKind::Model(ModelSpec {
            asset: "0123456789abcdef-12.glb".into(),
            part: 3,
        }),
        Transform::default(),
        Material::default(),
    );
    assert_eq!(s.get(m).unwrap().name, "Model");
    assert!(s.get(m).unwrap().kind.is_body());
    assert!(s.asset_names().any(|a| a == "0123456789abcdef-12.glb"));
    s.effects = Effects {
        soft_shadows: true,
        sun_size: 2.0,
        blurred_reflections: true,
        depth_blur: true,
        aperture: 0.5,
        focus: 3.0,
        sky_light: true,
        sky_light_amount: 0.7,
    };
    s.sky.set_time(9.0);
    s.sky.glow = 0.5;
    (s.sky.moon, s.sky.moon_phase) = (true, 0.6);
    (s.sky.stars, s.sky.star_density) = (true, 0.4);
    (s.sky.rainbow, s.sky.rainbow_strength) = (true, 0.8);
    let json = s.to_json();
    assert!(json.contains("\"version\": 6"));
    assert_eq!(Scene::from_json(&json).unwrap(), s);
}

#[test]
fn new_field_defaults() {
    let l = Lamp::default();
    assert_eq!((l.colour, l.strength, l.range), ([1.0; 3], 1.0, 5.0));
    assert_eq!(
        (l.shape, l.shadow_softness, l.gel),
        (LampShape::Point, 0.0, None)
    );
    let e = Effects::default();
    assert!(!e.soft_shadows && !e.blurred_reflections && !e.depth_blur && !e.sky_light);
    assert_eq!(
        (e.sun_size, e.aperture, e.focus, e.sky_light_amount),
        (1.0, 0.2, 6.0, 0.5)
    );
    let k = Sky::default();
    assert_eq!(k.time, None);
    assert!(!k.moon && !k.stars && !k.rainbow);
    assert_eq!(
        (k.glow, k.moon_phase, k.star_density, k.rainbow_strength),
        (0.0, 1.0, 0.5, 0.6) // R47
    );
    assert_eq!(Material::default().blur, 0.0);
}

#[test]
fn mix_covers_blur() {
    let a = Material::default();
    let b = Material {
        blur: 1.0,
        ..Material::default()
    };
    assert_eq!(a.mix(&b, 0.25).blur, 0.25);
}

fn child(s: &mut Scene, parent: u64, pos: Vec3) -> u64 {
    let id = s.add(
        ObjectKind::Shape(Shape::Cube),
        Transform {
            pos,
            ..Transform::default()
        },
        Material::default(),
    );
    s.get_mut(id).unwrap().parent = Some(parent);
    id
}

#[test]
fn world_matrix_composes_and_survives_cycles() {
    let mut s = new_scene();
    let outer = s.add(
        ObjectKind::Group,
        Transform {
            pos: Vec3::new(10.0, 0.0, 0.0),
            turn: Vec3::new(0.0, 90.0, 0.0),
            size: Vec3::splat(2.0),
        },
        Material::default(),
    );
    let inner = child(&mut s, outer, Vec3::new(0.0, 1.0, 0.0));
    s.get_mut(inner).unwrap().kind = ObjectKind::Group;
    let leaf = child(&mut s, inner, Vec3::new(1.0, 0.0, 0.0));
    let w = s.world_matrix(leaf);
    let want = s.get(outer).unwrap().at.matrix()
        * s.get(inner).unwrap().at.matrix()
        * s.get(leaf).unwrap().at.matrix();
    assert!(w.abs_diff_eq(want, 1e-5));
    // Local (1,1,0) in outer; Y 90 sends +x to -z; size 2; then +10 x.
    assert!(near(
        w.transform_point3(Vec3::ZERO),
        Vec3::new(10.0, 2.0, -2.0)
    ));
    assert_eq!(s.top_level(leaf), outer);
    assert_eq!(s.top_level(outer), outer);
    assert_eq!(s.children(outer), vec![inner]);
    assert_eq!(s.descendants(outer), vec![inner, leaf]);
    // A top-level object's world matrix is its own; a missing id is identity.
    let sphere = s.objects[1].id;
    assert_eq!(s.world_matrix(sphere), s.objects[1].at.matrix());
    assert_eq!(s.world_matrix(9999), glam::Mat4::IDENTITY);
    // A missing parent counts as the root.
    s.get_mut(sphere).unwrap().parent = Some(9999);
    assert_eq!(s.world_matrix(sphere), s.objects[1].at.matrix());
    assert_eq!(s.top_level(sphere), sphere);
    // A cycle stops instead of looping forever.
    s.get_mut(outer).unwrap().parent = Some(leaf);
    assert!(s.world_matrix(leaf).is_finite());
    s.top_level(leaf);
    assert_eq!(s.descendants(outer).len(), 2);
    s.get_mut(leaf).unwrap().parent = Some(leaf);
    assert_eq!(s.world_matrix(leaf), s.get(leaf).unwrap().at.matrix());
    assert_eq!(s.top_level(leaf), leaf);
}

#[test]
fn duplicate_and_remove_group_deep() {
    let mut s = new_scene();
    let base = s.objects.len();
    let g = s.add(ObjectKind::Group, Transform::default(), Material::default());
    let a = child(&mut s, g, Vec3::X);
    let sub = child(&mut s, g, Vec3::Y);
    s.get_mut(sub).unwrap().kind = ObjectKind::Group;
    let b = child(&mut s, sub, Vec3::Z);
    let d = s.duplicate(g).unwrap();
    assert_eq!(s.objects.len(), base + 8);
    let copy = s.get(d).unwrap();
    assert_eq!(copy.name, "Group copy");
    assert_eq!(copy.at.pos, Vec3::new(1.0, 0.0, 0.0));
    assert_eq!(copy.parent, None);
    // Same structure, new ids, children keep their own names and places.
    let kids = s.children(d);
    assert_eq!(kids.len(), 2);
    assert!(kids.iter().all(|k| ![a, sub, b].contains(k)));
    let names: Vec<_> = kids
        .iter()
        .map(|k| s.get(*k).unwrap().name.clone())
        .collect();
    assert_eq!(names, ["Cube", "Cube"]);
    assert_eq!(s.get(kids[0]).unwrap().at.pos, Vec3::X);
    let sub2 = kids[1];
    assert_eq!(s.get(sub2).unwrap().kind, ObjectKind::Group);
    let grand = s.children(sub2);
    assert_eq!(grand.len(), 1);
    assert_eq!(s.get(grand[0]).unwrap().at.pos, Vec3::Z);
    // The originals are untouched.
    assert_eq!(s.children(g), vec![a, sub]);
    assert_eq!(s.children(sub), vec![b]);
    let mut ids: Vec<u64> = s.objects.iter().map(|o| o.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), s.objects.len());
    // Duplicating a child copies it beside itself, in the same group.
    let a2 = s.duplicate(a).unwrap();
    assert_eq!(s.get(a2).unwrap().parent, Some(g));
    // Removing a group removes everything under it, nothing else.
    s.remove(g);
    for id in [g, a, sub, b, a2] {
        assert!(s.get(id).is_none());
    }
    assert_eq!(s.objects.len(), base + 4);
    s.remove(d);
    assert_eq!(s.objects.len(), base);
}

#[test]
fn set_time_noon_and_sunset() {
    let mut k = Sky::default();
    k.set_time(12.0);
    assert_eq!(k.time, Some(12.0));
    assert!((k.sun_elevation - 60.0).abs() < 1e-4);
    assert!((k.sun_azimuth - 180.0).abs() < 1e-4);
    k.set_time(18.0);
    assert!(k.sun_elevation.abs() < 1e-4);
    assert!((k.sun_azimuth - 270.0).abs() < 1e-4);
    k.set_time(6.0);
    assert!(k.sun_elevation.abs() < 1e-4);
    assert!((k.sun_azimuth - 90.0).abs() < 1e-4);
    k.set_time(9.0);
    assert!((k.sun_elevation - 60.0 * (std::f32::consts::PI / 4.0).sin()).abs() < 1e-4);
    assert!((k.sun_azimuth - 135.0).abs() < 1e-4);
    // Night: below the horizon.
    k.set_time(0.0);
    assert!((k.sun_elevation + 60.0).abs() < 1e-4);
    k.set_time(30.0);
    assert_eq!(k.time, Some(24.0));
}

#[test]
fn world_matrix_is_bitwise_own_without_parent() {
    let mut s = new_scene();
    for (turn, size) in [
        (Vec3::ZERO, Vec3::ONE),
        (Vec3::new(0.0, 45.0, 0.0), Vec3::new(2.0, 0.5, 1.0)),
        (Vec3::new(-30.0, 0.0, 170.0), Vec3::new(-1.0, 3.0, 0.25)),
        (Vec3::new(0.0, -0.0, 90.0), Vec3::splat(-0.001)),
    ] {
        let id = s.add(
            ObjectKind::Shape(Shape::Torus { minor: 0.3 }),
            Transform {
                pos: Vec3::new(-1.5, 0.0, 2.25),
                turn,
                size,
            },
            Material::default(),
        );
        let bits = |m: glam::Mat4| m.to_cols_array().map(f32::to_bits);
        let own = s.get(id).unwrap().at.matrix();
        assert_eq!(bits(s.world_matrix(id)), bits(own), "{turn} {size}");
        assert_eq!(bits(s.parent_matrix(id)), bits(glam::Mat4::IDENTITY));
    }
}

#[test]
fn parent_matrix_and_shown_follow_the_chain() {
    let mut s = new_scene();
    let g = s.add(
        ObjectKind::Group,
        Transform {
            pos: Vec3::new(0.0, 2.0, 0.0),
            turn: Vec3::new(0.0, 30.0, 0.0),
            size: Vec3::splat(2.0),
        },
        Material::default(),
    );
    let sub = child(&mut s, g, Vec3::X);
    s.get_mut(sub).unwrap().kind = ObjectKind::Group;
    let leaf = child(&mut s, sub, Vec3::Z);
    assert!(s.parent_matrix(leaf).abs_diff_eq(s.world_matrix(sub), 1e-6));
    assert!(
        (s.parent_matrix(leaf) * s.get(leaf).unwrap().at.matrix())
            .abs_diff_eq(s.world_matrix(leaf), 1e-6)
    );
    assert!(s.shown(leaf));
    s.get_mut(g).unwrap().visible = false;
    assert!(!s.shown(leaf) && !s.shown(sub) && !s.shown(g));
    assert!(s.shown(s.objects[1].id));
    assert!(!s.shown(9999));
}

#[test]
fn layout_matches_per_object_queries() {
    let mut s = new_scene();
    let outer = s.add(
        ObjectKind::Group,
        Transform {
            pos: Vec3::new(1.0, -0.0, 2.0),
            turn: Vec3::new(10.0, 45.0, -0.0),
            size: Vec3::new(2.0, 1.0, -0.5),
        },
        Material::default(),
    );
    let inner = child(&mut s, outer, Vec3::new(0.0, 1.0, -0.0));
    s.get_mut(inner).unwrap().kind = ObjectKind::Group;
    s.get_mut(inner).unwrap().at.turn = Vec3::new(0.0, 0.0, 30.0);
    let leaf = child(&mut s, inner, Vec3::new(1.0, 0.0, 0.0));
    s.get_mut(leaf).unwrap().at.turn = Vec3::new(-20.0, 0.0, 0.0);
    // A loop a ↔ b, with c hanging under a.
    let a = child(&mut s, outer, Vec3::X);
    let b = child(&mut s, a, Vec3::Y);
    s.get_mut(a).unwrap().parent = Some(b);
    s.get_mut(a).unwrap().at.turn = Vec3::new(0.0, 60.0, 0.0);
    let c = child(&mut s, a, Vec3::Z);
    // Its own parent, a missing parent, and a hidden group.
    let selfish = child(&mut s, 0, Vec3::ONE);
    s.get_mut(selfish).unwrap().parent = Some(selfish);
    child(&mut s, 9999, Vec3::NEG_ONE);
    let hidden = s.add(ObjectKind::Group, Transform::default(), Material::default());
    s.get_mut(hidden).unwrap().visible = false;
    let under = child(&mut s, hidden, Vec3::ONE);
    let l = s.layout();
    let bits = |m: glam::Mat4| m.to_cols_array().map(f32::to_bits);
    for (i, o) in s.objects.iter().enumerate() {
        assert_eq!(l.index(o.id), Some(i));
        assert_eq!(bits(l.world[i]), bits(s.world_matrix(o.id)), "{}", o.id);
        assert_eq!(l.shown[i], s.shown(o.id), "{}", o.id);
        assert_eq!(l.top[i], s.top_level(o.id), "{}", o.id);
    }
    assert_eq!(l.top_of(leaf), outer);
    assert!(!l.shown[l.index(under).unwrap()]);
    // In a loop, each is its own top (so keeps its bead); c tops at a.
    assert_eq!((s.top_level(a), s.top_level(b)), (a, b));
    assert_eq!(s.top_level(c), a);
    assert_eq!(l.top_of(9999), 9999);
}

#[test]
fn v4_loads_as_v6() {
    let json = new_scene()
        .to_json()
        .replace("\"version\": 6", "\"version\": 4");
    let s = Scene::from_json(&json).unwrap();
    assert_eq!(s.version, 6);
    assert!(s.to_json().contains("\"version\": 6"));
    assert!(!s.sky.clouds3d);
    assert_eq!((s.sky.cloud_thickness, s.sky.cloud_density), (30.0, 0.15));
}

fn rich_material() -> Material {
    Material {
        texture: Some(Texture {
            asset: "tex.png".into(),
            mapping: Mapping::Sphere,
            scale: 2.0,
            name: "Tex".into(),
        }),
        layers: vec![
            Layer {
                pattern: Pattern::Rust,
                drives: Drive::Colour,
                amount: 0.5,
                scale: 1.5,
                colour: [0.5, 0.2, 0.1],
            },
            Layer {
                pattern: Pattern::Noise,
                drives: Drive::Bump,
                amount: 0.25,
                scale: 3.0,
                colour: [1.0; 3],
            },
        ],
        volume: Some(Volume {
            density: 2.0,
            colour: [0.8; 3],
            patchiness: 0.4,
        }),
        ..Material::default()
    }
}

#[test]
fn material_new_fields_round_trip() {
    let mut s = new_scene();
    s.add(
        ObjectKind::Shape(Shape::Slab),
        Transform::default(),
        rich_material(),
    );
    s.add(
        ObjectKind::Shape(Shape::CloudPlane),
        Transform::default(),
        Material::default(),
    );
    s.sky.clouds3d = true;
    s.sky.cloud_thickness = 12.0;
    s.sky.cloud_density = 0.2;
    assert_eq!(Scene::from_json(&s.to_json()).unwrap(), s);
    // An old material has none of the new fields.
    let new = serde_json::to_string(&Material::default()).unwrap();
    let old = new.replace(",\"texture\":null,\"layers\":[],\"volume\":null", "");
    assert_ne!(old, new, "the new fields were stripped");
    let m: Material = serde_json::from_str(&old).unwrap();
    assert_eq!(m, Material::default());
}

#[test]
fn mix_layers_texture_volume() {
    let a = rich_material();
    let mut b = rich_material();
    b.layers[0].amount = 1.0;
    b.layers[0].colour = [0.1, 0.2, 0.3];
    b.volume.as_mut().unwrap().density = 4.0;
    b.texture.as_mut().unwrap().asset = "other.png".into();
    let lo = a.mix(&b, 0.25);
    assert_eq!(lo.layers[0].amount, 0.625);
    assert_eq!(lo.volume.as_ref().unwrap().density, 2.5);
    assert_eq!(lo.texture.as_ref().unwrap().asset, "tex.png");
    assert_eq!(a.mix(&b, 0.75).texture.unwrap().asset, "other.png");
    // Different layer counts and a missing volume: the nearer side.
    let plain = Material::default();
    assert_eq!(a.mix(&plain, 0.25).layers.len(), 2);
    assert!(a.mix(&plain, 0.25).volume.is_some());
    assert!(a.mix(&plain, 0.75).layers.is_empty());
    assert!(a.mix(&plain, 0.75).volume.is_none());
    assert!(a.mix(&plain, 0.75).texture.is_none());
}

#[test]
fn asset_names_include_textures() {
    let mut s = new_scene();
    let tex = |n: &str| Material {
        texture: Some(Texture {
            asset: n.into(),
            mapping: Mapping::Flat,
            scale: 1.0,
            name: String::new(),
        }),
        ..Material::default()
    };
    s.add(
        ObjectKind::Shape(Shape::Cube),
        Transform::default(),
        tex("a.png"),
    );
    let mut spec = TerrainSpec::new("h.png".into(), 64);
    spec.look.cliffs = tex("b.png");
    spec.look.peaks = tex("c.png");
    s.add(
        ObjectKind::Terrain(spec),
        Transform::default(),
        Material::default(),
    );
    let names: Vec<&str> = s.asset_names().collect();
    for n in ["a.png", "h.png", "b.png", "c.png"] {
        assert!(names.contains(&n), "{n} missing from {names:?}");
    }
}

#[test]
fn v5_loads_as_v6() {
    // A stage 4b file has no `combine` and no `symmetric`.
    let mut s = new_scene();
    s.add(
        ObjectKind::Terrain(TerrainSpec::new("h.png".into(), 64)),
        Transform::default(),
        Material::default(),
    );
    let mut v: serde_json::Value = serde_json::from_str(&s.to_json()).unwrap();
    v["version"] = 5.into();
    for o in v["objects"].as_array_mut().unwrap() {
        o.as_object_mut().unwrap().remove("combine");
        if let Some(t) = o["kind"].get_mut("Terrain") {
            t.as_object_mut().unwrap().remove("symmetric");
        }
    }
    let json = v.to_string();
    assert!(!json.contains("combine") && !json.contains("symmetric"));
    let l = Scene::from_json(&json).unwrap();
    assert_eq!(l.version, 6);
    assert!(l.objects.iter().all(|o| o.combine == Combine::Normal));
    assert!(matches!(
        &l.objects.last().unwrap().kind,
        ObjectKind::Terrain(t) if !t.symmetric
    ));
    assert!(l.to_json().contains("\"version\": 6"));
}

#[test]
fn new_fields_round_trip() {
    let mut s = new_scene();
    let blob = s.add(
        ObjectKind::Shape(Shape::Blob { strength: 1.5 }),
        Transform::default(),
        Material::default(),
    );
    let rock = s.add(
        ObjectKind::Rock(RockSpec {
            seed: 9,
            roughness: 0.2,
            sharpness: 0.9,
        }),
        Transform::default(),
        Material::default(),
    );
    let leaves = Material {
        texture: Some(Texture {
            asset: "leaf.png".into(),
            mapping: Mapping::Flat,
            scale: 1.0,
            name: "leaf".into(),
        }),
        ..Material::default()
    };
    let tree = s.add(
        ObjectKind::Tree(TreeSpec {
            kind: TreeKind::Palm,
            seed: 5,
            height: 7.0,
            trunk: 0.4,
            branches: 2,
            leaf_size: 1.2,
            leaf_density: 0.5,
            leaves,
        }),
        Transform::default(),
        Material::default(),
    );
    let mut t = TerrainSpec::new("h.png".into(), 64);
    t.symmetric = true;
    let ter = s.add(
        ObjectKind::Terrain(t),
        Transform::default(),
        Material::default(),
    );
    for id in [blob, rock] {
        s.objects.iter_mut().find(|o| o.id == id).unwrap().combine = Combine::KeepsOverlap;
    }
    s.objects.iter_mut().find(|o| o.id == ter).unwrap().combine = Combine::Cuts;
    let back = Scene::from_json(&s.to_json()).unwrap();
    assert_eq!(back, s);
    let by = |id| back.objects.iter().find(|o| o.id == id).unwrap();
    assert!(by(tree).kind.is_body() && by(rock).kind.is_body());
    assert!(by(blob).kind.holds_volume());
    assert_eq!(by(blob).combine, Combine::KeepsOverlap);
    assert_eq!(by(blob).name, "Blob");
    assert!(back.asset_names().any(|n| n == "leaf.png"));
    // Defaults.
    assert_eq!(TreeSpec::default().kind, TreeKind::Leafy);
    assert_eq!(TreeSpec::default().height, 6.0);
    assert_eq!(RockSpec::default().roughness, 0.6);
    let d: Shape = serde_json::from_str("{\"Blob\":{}}").unwrap();
    assert_eq!(d, Shape::Blob { strength: 1.0 });
}
