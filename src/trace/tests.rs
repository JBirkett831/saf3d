use super::*;
use crate::scene::presets::preset;
use crate::scene::{Camera, Material, ObjectKind, Pattern, Quality, Scene, Shape, Sky, Transform};
use glam::Vec3;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// An empty scene with a clear sky (no clouds, haze or fog) and the given camera.
fn empty(cam: Camera) -> Scene {
    let mut s = crate::scene::new_scene();
    s.objects.clear();
    s.camera = cam;
    s.sky = Sky {
        cloud_cover: 0.0,
        haze: 0.0,
        fog: 0.0,
        ..Sky::default()
    };
    s
}

fn place(pos: Vec3, size: f32) -> Transform {
    Transform {
        pos,
        size: Vec3::splat(size),
        ..Transform::default()
    }
}

/// A matte, opaque single colour.
fn matte(c: Rgb) -> Material {
    Material {
        name: "Matte".into(),
        colour: c,
        colour2: c,
        pattern: Pattern::None,
        gloss: 0.0,
        mirror: 0.0,
        clear: 0.0,
        bump: 0.0,
        metal: false,
        ..preset("Plastic").unwrap()
    }
}

const RED: Rgb = [0.8, 0.03, 0.03];
const GREY: Rgb = [0.3, 0.3, 0.3];

fn add(s: &mut Scene, shape: Shape, at: Transform, m: Material) -> u64 {
    s.add(ObjectKind::Shape(shape), at, m)
}

fn is_red(c: Rgb) -> bool {
    c[0] > 0.03 && c[0] > 2.0 * c[1] && c[0] > 2.0 * c[2]
}

fn finite(c: Rgb) -> bool {
    c.iter().all(|v| v.is_finite() && *v >= 0.0)
}

/// Linear colours of every pixel, one centred sample each.
fn image(s: &Scene, w: u32, h: u32) -> Vec<Rgb> {
    let t = Tracer::new(s, (w, h));
    (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| t.pixel(x, y, 1))
        .collect()
}

/// Nearest positive hit of a ray with a sphere.
fn ray_sphere(o: Vec3, d: Vec3, c: Vec3, r: f32) -> Option<f32> {
    let oc = o - c;
    let b = oc.dot(d);
    let disc = b * b - (oc.dot(oc) - r * r);
    if disc < 0.0 {
        return None;
    }
    let sq = disc.sqrt();
    [-b - sq, -b + sq].into_iter().find(|t| *t > 1e-4)
}

fn reflect(d: Vec3, n: Vec3) -> Vec3 {
    d - 2.0 * d.dot(n) * n
}

/// Pixels of the camera ray that hits the sphere (c, r) before any of `others`.
fn sphere_mask(t: &Tracer, w: u32, h: u32, c: Vec3, r: f32) -> Vec<(u32, u32, Vec3, Vec3)> {
    let mut out = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let ray = t.camera_ray(x as f32 + 0.5, y as f32 + 0.5);
            if let Some(th) = ray_sphere(ray.o, ray.d, c, r) {
                let p = ray.at(th);
                out.push((x, y, p, ray.d));
            }
        }
    }
    out
}

#[test]
fn sky_pixel_at_top_is_blue() {
    let mut s = crate::scene::new_scene();
    s.sky.cloud_cover = 0.0;
    let (w, h) = (48, 32);
    let t = Tracer::new(&s, (w, h));
    let c = t.pixel(w / 2, 0, 1);
    assert!(c[2] > c[0] && c[2] > c[1] * 0.9 && c[2] > 0.1, "{c:?}");
}

#[test]
fn chrome_sphere_reflects_ground() {
    let mut s = empty(Camera::look_at(
        Vec3::new(0.0, 1.0, 5.0),
        Vec3::new(0.0, 1.0, 0.0),
        40.0,
    ));
    s.sky.sun_azimuth = 0.0; // from behind the camera: the ground the ball sees is lit
    let green = [0.05, 0.5, 0.05];
    add(&mut s, Shape::Ground, Transform::default(), matte(green));
    add(
        &mut s,
        Shape::Sphere,
        place(Vec3::new(0.0, 1.0, 0.0), 1.0),
        preset("Chrome").unwrap(),
    );
    let (w, h) = (48, 32);
    let t = Tracer::new(&s, (w, h));
    // The sphere's lower part, just above its bottom edge (centre row 16, radius ≈ 8.8 px).
    let c = t.pixel(w / 2, 22, 1);
    // A direct view of the ground, for scale.
    let g = t.shade(
        &Ray {
            o: Vec3::new(0.0, 1.0, 5.0),
            d: (Vec3::new(2.5, 0.0, 2.0) - Vec3::new(0.0, 1.0, 5.0)).normalize(),
        },
        0,
    );
    assert!(c[1] > 2.0 * c[0] && c[1] > 2.0 * c[2], "not green: {c:?}");
    assert!(c[1] > 0.4 * g[1], "too dark: {c:?} vs ground {g:?}");
}

#[test]
fn chrome_reflects_other_objects() {
    let mut s = empty(Camera::look_at(
        Vec3::new(0.0, 1.0, 5.0),
        Vec3::new(0.0, 1.0, 0.0),
        40.0,
    ));
    add(&mut s, Shape::Ground, Transform::default(), matte(GREY));
    let centre = Vec3::new(0.0, 1.0, 0.0);
    add(
        &mut s,
        Shape::Sphere,
        place(centre, 1.0),
        preset("Chrome").unwrap(),
    );
    let cube = add(
        &mut s,
        Shape::Cube,
        place(Vec3::new(2.2, 1.0, 1.2), 0.5),
        matte(RED),
    );
    let (w, h) = (96, 64);
    let count = |s: &Scene| {
        let t = Tracer::new(s, (w, h));
        let mut right = 0;
        let mut left = 0;
        for (x, y, _, _) in sphere_mask(&t, w, h, centre, 1.0) {
            if is_red(t.pixel(x, y, 1)) {
                if x >= w / 2 {
                    right += 1;
                } else {
                    left += 1;
                }
            }
        }
        (right, left)
    };
    let (right, left) = count(&s);
    assert!(right >= 5, "red cube not reflected: {right} red pixels");
    assert_eq!(left, 0, "red on the side away from the cube");
    s.get_mut(cube).unwrap().visible = false;
    assert_eq!(count(&s), (0, 0), "hidden cube still reflected");
}

#[test]
fn mirrors_reflect_each_other() {
    let mut s = empty(Camera::look_at(
        Vec3::new(0.0, 1.0, 6.0),
        Vec3::new(0.0, 1.0, 0.0),
        45.0,
    ));
    add(&mut s, Shape::Ground, Transform::default(), matte(GREY));
    let a = Vec3::new(-1.1, 1.0, 0.0);
    let b = Vec3::new(1.1, 1.0, 0.0);
    let chrome = preset("Chrome").unwrap();
    add(&mut s, Shape::Sphere, place(a, 1.0), chrome.clone());
    add(&mut s, Shape::Sphere, place(b, 1.0), chrome);
    // A red wall behind the camera: out of the picture, but the spheres see it.
    let red_wall = add(
        &mut s,
        Shape::Square,
        Transform {
            pos: Vec3::new(0.0, 1.0, 12.0),
            turn: Vec3::new(90.0, 0.0, 0.0),
            size: Vec3::new(30.0, 1.0, 30.0),
        },
        matte(RED),
    );
    // Only the pixels on A are traced, so a fine grid stays cheap.
    let (w, h) = (320, 240);
    let t = Tracer::new(&s, (w, h));
    // Pixels on sphere A whose reflection lands on sphere B: their colour can only
    // come from B's shading, so red there is the red wall seen in B seen in A.
    let via_b: Vec<(u32, u32)> = sphere_mask(&t, w, h, a, 1.0)
        .into_iter()
        .filter(|&(_, _, p, d)| {
            let r = reflect(d, (p - a).normalize());
            ray_sphere(p, r, b, 1.0).is_some()
        })
        .map(|(x, y, _, _)| (x, y))
        .collect();
    assert!(via_b.len() >= 20, "B barely visible in A: {}", via_b.len());
    // And some of those show A again inside B (A in B in A).
    let a_in_b_in_a = sphere_mask(&t, w, h, a, 1.0)
        .into_iter()
        .filter(|&(_, _, p, d)| {
            let r = reflect(d, (p - a).normalize());
            ray_sphere(p, r, b, 1.0).is_some_and(|tb| {
                let q = p + r * tb;
                let r2 = reflect(r, (q - b).normalize());
                ray_sphere(q, r2, a, 1.0).is_some()
            })
        })
        .count();
    assert!(a_in_b_in_a >= 4, "A in B in A too small: {a_in_b_in_a}");
    let red = |t: &Tracer| {
        via_b
            .iter()
            .filter(|&&(x, y)| is_red(t.pixel(x, y, 1)))
            .count()
    };
    let with = red(&t);
    assert!(
        with * 4 >= via_b.len(),
        "red wall not seen in B's reflection inside A: {with} of {}",
        via_b.len()
    );
    s.get_mut(red_wall).unwrap().visible = false;
    assert_eq!(red(&Tracer::new(&s, (w, h))), 0);
}

#[test]
fn water_and_glass_reflect_objects() {
    // Red sphere above water: its reflection shows in the water below it.
    let cam = Camera::look_at(Vec3::new(0.0, 0.8, 5.0), Vec3::new(0.0, 0.3, 0.0), 40.0);
    let ball = Vec3::new(0.0, 1.0, 0.0);
    let (w, h) = (64, 48);

    let reflected = |s: &Scene, plane_y: f32| -> Vec<(u32, u32)> {
        let t = Tracer::new(s, (w, h));
        let mut out = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let ray = t.camera_ray(x as f32 + 0.5, y as f32 + 0.5);
                if ray.d.y >= 0.0 {
                    continue;
                }
                let tp = (plane_y - ray.o.y) / ray.d.y;
                if ray_sphere(ray.o, ray.d, ball, 0.6).is_some_and(|ts| ts < tp) {
                    continue;
                }
                let p = ray.at(tp);
                let r = reflect(ray.d, Vec3::Y);
                if ray_sphere(p, r, ball, 0.6).is_some() {
                    out.push((x, y));
                }
            }
        }
        out
    };
    let redness = |s: &Scene, px: &[(u32, u32)]| {
        let t = Tracer::new(s, (w, h));
        let reddish = px
            .iter()
            .filter(|&&(x, y)| {
                let c = t.pixel(x, y, 1);
                c[0] > c[2]
            })
            .count();
        reddish as f32 / px.len() as f32
    };

    let mut s = empty(cam);
    add(
        &mut s,
        Shape::Water,
        Transform::default(),
        preset("Water").unwrap(),
    );
    // A low sun from behind the camera lights the ball's underside that the water sees.
    s.sky.sun_azimuth = 0.0;
    s.sky.sun_elevation = 20.0;
    let id = add(&mut s, Shape::Sphere, place(ball, 0.6), matte(RED));
    let px = reflected(&s, 0.0);
    assert!(px.len() >= 10, "{}", px.len());
    let with = redness(&s, &px);
    assert!(with > 0.6, "water reflection not red: {with}");
    s.get_mut(id).unwrap().visible = false;
    let without = redness(&s, &px);
    assert!(without < 0.1, "red without the sphere: {without}");

    // The same over a glass floor seen at a low angle (Fresnel reflection).
    let mut s = empty(Camera::look_at(
        Vec3::new(0.0, 0.5, 6.0),
        Vec3::new(0.0, 0.3, 0.0),
        40.0,
    ));
    add(&mut s, Shape::Ground, Transform::default(), matte(GREY));
    add(
        &mut s,
        Shape::Square,
        place(Vec3::new(0.0, 0.02, 0.0), 20.0),
        preset("Glass").unwrap(),
    );
    s.sky.sun_azimuth = 0.0;
    s.sky.sun_elevation = 20.0;
    let id = add(&mut s, Shape::Sphere, place(ball, 0.6), matte(RED));
    let px = reflected(&s, 0.02);
    assert!(px.len() >= 10, "{}", px.len());
    let with = redness(&s, &px);
    assert!(with > 0.6, "glass reflection not red: {with}");
    s.get_mut(id).unwrap().visible = false;
    assert!(redness(&s, &px) < 0.1);
}

#[test]
fn shadow_under_sphere_is_darker() {
    let cam_pos = Vec3::new(0.0, 2.0, 6.0);
    let mut s = empty(Camera::look_at(cam_pos, Vec3::ZERO, 45.0));
    add(&mut s, Shape::Ground, Transform::default(), matte(GREY));
    let id = add(
        &mut s,
        Shape::Sphere,
        place(Vec3::new(0.0, 1.0, 0.0), 1.0),
        matte([0.6, 0.6, 0.6]),
    );
    let sun = sky::SkyShade::new(&s.sky).sun_dir();
    // The shadow centre: the sphere centre pushed down along the sun to the ground.
    let shadow = Vec3::new(0.0, 1.0, 0.0) - sun * (1.0 / sun.y);
    let lit = shadow + Vec3::new(3.0, 0.0, 0.0) * sun.x.signum() * -1.0 + Vec3::Z;
    let look = |s: &Scene, p: Vec3| {
        let t = Tracer::new(s, (64, 48));
        let c = t.shade(
            &Ray {
                o: cam_pos,
                d: (p - cam_pos).normalize(),
            },
            0,
        );
        c[0] + c[1] + c[2]
    };
    let (sh, li) = (look(&s, shadow), look(&s, lit));
    assert!(sh < 0.6 * li, "shadow {sh} vs lit {li}");
    // Glass casts a lighter shadow than an opaque ball.
    s.get_mut(id).unwrap().material = preset("Glass").unwrap();
    let glass = look(&s, shadow);
    assert!(
        glass > sh * 1.5 && glass < li,
        "glass {glass}, opaque {sh}, lit {li}"
    );
}

#[test]
fn glass_sphere_flips_background() {
    let mut s = empty(Camera::look_at(Vec3::new(0.0, 0.0, 5.0), Vec3::ZERO, 40.0));
    s.sky.sun_azimuth = 0.0; // light the backdrop's front
    let stand = |x: f32, c: Rgb| {
        (
            Transform {
                pos: Vec3::new(x, 0.0, -4.0),
                turn: Vec3::new(90.0, 0.0, 0.0),
                size: Vec3::new(2.5, 1.0, 3.0),
            },
            matte(c),
        )
    };
    let (at, m) = stand(-2.5, [0.8, 0.02, 0.02]);
    add(&mut s, Shape::Square, at, m);
    let (at, m) = stand(2.5, [0.02, 0.02, 0.8]);
    add(&mut s, Shape::Square, at, m);
    add(
        &mut s,
        Shape::Sphere,
        place(Vec3::ZERO, 1.0),
        preset("Glass").unwrap(),
    );
    let (w, h) = (64, 48);
    let t = Tracer::new(&s, (w, h));
    let red = |c: Rgb| c[0] > 2.0 * c[2];
    let blue = |c: Rgb| c[2] > 2.0 * c[0];
    let row = h / 2;
    // Outside the sphere: red left, blue right.
    assert!(red(t.pixel(4, row, 1)), "{:?}", t.pixel(4, row, 1));
    assert!(blue(t.pixel(w - 5, row, 1)), "{:?}", t.pixel(w - 5, row, 1));
    // Through it: swapped.
    let l = t.pixel(w / 2 - 6, row, 1);
    let r = t.pixel(w / 2 + 5, row, 1);
    assert!(blue(l), "left of centre through glass: {l:?}");
    assert!(red(r), "right of centre through glass: {r:?}");
}

#[test]
fn nested_glass_terminates() {
    let mut s = empty(Camera::look_at(
        Vec3::new(0.0, 0.2, 0.0),
        Vec3::new(1.0, 0.1, -1.0),
        60.0,
    ));
    add(
        &mut s,
        Shape::Water,
        Transform::default(),
        preset("Water").unwrap(),
    );
    let glass = preset("Glass").unwrap();
    add(&mut s, Shape::Sphere, place(Vec3::ZERO, 2.0), glass.clone());
    add(&mut s, Shape::Sphere, place(Vec3::ZERO, 1.0), glass.clone());
    add(
        &mut s,
        Shape::Cube,
        place(Vec3::new(0.3, 0.0, 0.0), 0.5),
        glass,
    );
    let start = Instant::now();
    let img = image(&s, 48, 32);
    let took = start.elapsed();
    assert!(img.iter().all(|c| finite(*c)));
    assert!(took < Duration::from_secs(2), "took {took:?}");
}

#[test]
fn camera_under_ground_is_finite() {
    let mut s = crate::scene::new_scene();
    add(
        &mut s,
        Shape::Water,
        place(Vec3::new(0.0, 0.3, 0.0), 1.0),
        preset("Water").unwrap(),
    );
    let sand = preset("Sand").unwrap();
    for target in [
        Vec3::new(0.0, -1.0, 0.0),
        Vec3::new(0.0, 3.0, 0.0),
        Vec3::new(0.0, -5.0, 0.0),
    ] {
        s.camera = Camera::look_at(Vec3::new(0.0, -1.0, 5.0), target, 60.0);
        let img = image(&s, 48, 32);
        assert!(
            img.iter().all(|c| finite(*c)),
            "non-finite looking at {target}"
        );
    }
    // A level view under the ground sees darkened ground, not black or the sky.
    let t = Tracer::new(&s, (48, 32));
    let c = t.shade(
        &Ray {
            o: Vec3::new(0.0, -1.0, 5.0),
            d: Vec3::NEG_Z,
        },
        0,
    );
    let sum = |c: Rgb| c[0] + c[1] + c[2];
    assert!(sum(c) > 0.0 && sum(c) < sum(sand.colour), "{c:?}");
    assert!(c[0] > c[2], "not the ground's colour: {c:?}");
}

#[test]
fn fog_pulls_far_ground_to_fog_colour() {
    let cam = Vec3::new(0.0, 1.5, 0.0);
    let mut s = empty(Camera::look_at(cam, Vec3::new(0.0, 0.0, -5.0), 45.0));
    s.sky.fog = 1.0;
    s.sky.fog_height = 3.0;
    s.sky.fog_colour = [1.0, 0.0, 1.0];
    add(&mut s, Shape::Ground, Transform::default(), matte(GREY));
    let t = Tracer::new(&s, (48, 32));
    let at = |p: Vec3| {
        t.shade(
            &Ray {
                o: cam,
                d: (p - cam).normalize(),
            },
            0,
        )
    };
    let dist = |c: Rgb| {
        let f = [1.0, 0.0, 1.0];
        (0..3).map(|i| (c[i] - f[i]).abs()).sum::<f32>()
    };
    let near = dist(at(Vec3::new(0.0, 0.0, -2.0)));
    let far = dist(at(Vec3::new(0.0, 0.0, -400.0)));
    assert!(far < 0.1, "far ground {far} from fog");
    assert!(near > far + 0.3, "near {near}, far {far}");
}

fn quick(s: &Scene, size: (u32, u32), q: Quality) -> Frame {
    render(s, size, q, &AtomicBool::new(false), |_| {}).expect("not stopped")
}

#[test]
fn same_render_twice_identical() {
    let s = reference_scene();
    let a = quick(&s, (64, 36), Quality::Good);
    let b = quick(&s, (64, 36), Quality::Good);
    assert!(a.rgba == b.rgba);
    let one = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap();
    let c = one.install(|| quick(&s, (64, 36), Quality::Good));
    assert!(a.rgba == c.rgba, "differs with one thread");
    // Not a blank picture.
    let distinct: std::collections::HashSet<&[u8]> = a.rgba.chunks(4).collect();
    assert!(distinct.len() > 50);
}

#[test]
fn stop_returns_none_quickly() {
    // Its own threads: on the shared pool, other tests' renders (which
    // never stop) can hold the workers for seconds.
    rayon::ThreadPoolBuilder::new()
        .build()
        .unwrap()
        .install(stop_returns_none_quickly_here);
}

fn stop_returns_none_quickly_here() {
    let s = reference_scene();
    let stop = AtomicBool::new(true);
    let start = Instant::now();
    assert!(render(&s, (1920, 1080), Quality::Best, &stop, |_| {}).is_none());
    assert!(start.elapsed() < Duration::from_millis(300));

    let stop = AtomicBool::new(false);
    let (res, since) = std::thread::scope(|sc| {
        let stopped_at = sc.spawn(|| {
            std::thread::sleep(Duration::from_millis(300));
            stop.store(true, Ordering::SeqCst);
            Instant::now()
        });
        let res = render(&s, (1920, 1080), Quality::Best, &stop, |_| {});
        let end = Instant::now();
        (res, end - stopped_at.join().unwrap())
    });
    assert!(res.is_none());
    assert!(since < Duration::from_secs(1), "stopped after {since:?}");
}

#[test]
fn frames_progress_and_last_is_done() {
    let s = reference_scene();
    let (w, h) = (80, 48);
    let mut frames: Vec<Frame> = Vec::new();
    let last = render(&s, (w, h), Quality::Good, &AtomicBool::new(false), |f| {
        frames.push(f.clone())
    })
    .unwrap();
    assert!(frames.len() >= 5);
    assert!(frames.iter().all(|f| f.passes == 5 && f.w == w && f.h == h));
    assert!(frames.iter().all(|f| f.rgba.len() == (w * h * 4) as usize));
    let passes: Vec<u32> = frames.iter().map(|f| f.pass).collect();
    assert!(passes.windows(2).all(|p| p[0] <= p[1]), "{passes:?}");
    for p in 1..=5 {
        assert!(passes.contains(&p), "{passes:?}");
    }
    let n = frames.len();
    assert!(frames[..n - 1].iter().all(|f| !f.done));
    assert!(frames[n - 1].done && last.done);
    assert!(frames[n - 1].rgba == last.rgba);
    assert!(last.rgba.chunks(4).all(|p| p[3] == 255));
    // Progress by work done: rising, below 1 until the last frame, and the
    // cheap coarse passes are a small part of a Good render.
    let prog: Vec<f32> = frames.iter().map(|f| f.progress).collect();
    assert!(prog.windows(2).all(|p| p[0] <= p[1]), "{prog:?}");
    assert!(frames[..n - 1].iter().all(|f| f.progress < 1.0), "{prog:?}");
    assert!(frames[0].progress > 0.0);
    assert_eq!(last.progress, 1.0);
    let coarse = frames.iter().find(|f| f.pass == 4).unwrap().progress;
    assert!(coarse < 0.5, "{prog:?}");

    // Pass 1 is ⅛ resolution: each 8×8 block is one colour.
    let f1 = &frames[0];
    assert_eq!(f1.pass, 1);
    let px = |f: &Frame, x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        [f.rgba[i], f.rgba[i + 1], f.rgba[i + 2]]
    };
    for by in (0..h).step_by(8) {
        for bx in (0..w).step_by(8) {
            let c = px(f1, bx, by);
            for y in by..(by + 8).min(h) {
                for x in bx..(bx + 8).min(w) {
                    assert_eq!(px(f1, x, y), c);
                }
            }
        }
    }
    // The final pass refines it.
    assert!(f1.rgba != last.rgba);

    // Draft stops after the full-resolution single-sample pass.
    let mut draft = Vec::new();
    let d = render(&s, (w, h), Quality::Draft, &AtomicBool::new(false), |f| {
        draft.push((f.pass, f.passes, f.done))
    })
    .unwrap();
    assert_eq!(
        draft,
        vec![(1, 4, false), (2, 4, false), (3, 4, false), (4, 4, true)]
    );
    assert!(d.done);
}

#[test]
fn material_ball_nonuniform() {
    let side: u32 = 32;
    let chrome = material_ball(&preset("Chrome").unwrap(), side);
    assert_eq!(chrome.len(), (side * side * 4) as usize);
    assert!(chrome.chunks(4).all(|p| p[3] == 255));
    let distinct: std::collections::HashSet<&[u8]> = chrome.chunks(4).collect();
    assert!(distinct.len() > 40, "{} colours", distinct.len());
    let plastic = material_ball(&preset("Plastic").unwrap(), side);
    let diff: u64 = chrome
        .iter()
        .zip(&plastic)
        .map(|(a, b)| u64::from(a.abs_diff(*b)))
        .sum();
    assert!(
        diff > u64::from(side * side) * 20,
        "chrome and plastic balls look alike: {diff}"
    );
    // The ball sits in the middle: its centre is red for plastic.
    let i = ((side / 2 * side + side / 2) * 4) as usize;
    assert!(plastic[i] > 2 * plastic[i + 2], "{:?}", &plastic[i..i + 3]);
}

#[test]
#[ignore]
fn reference_1080p_under_30s() {
    let s = reference_scene();
    let start = Instant::now();
    let mut first = None;
    let f = render(
        &s,
        (1920, 1080),
        Quality::Good,
        &AtomicBool::new(false),
        |_| {
            first.get_or_insert_with(|| start.elapsed());
        },
    )
    .expect("not stopped");
    let took = start.elapsed();
    let first = first.expect("a frame arrived");
    eprintln!("reference 1920x1080 Good: first frame {first:?}, total {took:?}");
    assert!(f.done);
    assert!(
        first <= Duration::from_secs(1),
        "first frame took {first:?}"
    );
    assert!(took < Duration::from_secs(30), "took {took:?}");
}

/// Writes the reference scene to `$SAF3D_REF_PNG` (default: temp dir) for a look.
#[test]
#[ignore]
fn write_reference_png() {
    let path = std::env::var_os("SAF3D_REF_PNG")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("saf3d-ref.png"));
    let (w, h) = (960, 540);
    let f = quick(&reference_scene(), (w, h), Quality::Good);
    let file = std::fs::File::create(&path).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()
        .unwrap()
        .write_image_data(&f.rgba)
        .unwrap();
    eprintln!("wrote {}", path.display());
}

// ---- Text, logos and pictures ---------------------------------------------------

fn text(s: &str) -> ObjectKind {
    ObjectKind::Text(crate::scene::TextSpec {
        text: s.to_string(),
        ..crate::scene::TextSpec::default()
    })
}

fn brightest(c: Rgb) -> f32 {
    c[0].max(c[1]).max(c[2])
}

#[test]
fn glass_text_refracts() {
    let mut s = empty(Camera::look_at(Vec3::new(0.0, 0.0, 5.0), Vec3::ZERO, 40.0));
    s.sky.sun_azimuth = 0.0; // light the backdrop's front
    let mut checker = preset("Checker").unwrap();
    checker.colour = [0.15; 3];
    checker.colour2 = [0.8; 3];
    checker.pattern_scale = 0.3;
    checker.gloss = 0.0;
    add(
        &mut s,
        Shape::Square,
        Transform {
            pos: Vec3::new(0.0, 0.0, -3.0),
            turn: Vec3::new(90.0, 0.0, 0.0),
            size: Vec3::new(6.0, 1.0, 6.0),
        },
        checker,
    );
    let id = s.add(
        text("Saf3D"),
        Transform::default(),
        preset("Glass").unwrap(),
    );
    let with = image(&s, 64, 64);
    s.get_mut(id).unwrap().visible = false;
    let without = image(&s, 64, 64);
    assert!(with.iter().all(|c| finite(*c)), "NaN or negative pixels");
    let changed = with
        .iter()
        .zip(&without)
        .filter(|(a, b)| (0..3).map(|i| (a[i] - b[i]).abs()).sum::<f32>() > 0.05)
        .count();
    assert!(changed > 64 * 64 / 20, "only {changed} pixels changed");
    for (i, (a, b)) in with.iter().zip(&without).enumerate() {
        if brightest(*b) > 0.1 {
            assert!(
                brightest(*a) > 0.02,
                "black hole at pixel {i}: {a:?} (background {b:?})"
            );
        }
    }
}

#[test]
fn picture_cutout_passes_rays_and_shadows() {
    crate::io::assets::test_dir();
    // 4×4: the left two columns clear, the right two opaque red.
    let px: Vec<u8> = (0..16)
        .flat_map(|i| {
            if i % 4 >= 2 {
                [255, 0, 0, 255]
            } else {
                [0, 0, 0, 0]
            }
        })
        .collect();
    let name = crate::io::assets::put(&crate::io::png::encode_png(4, 4, &px), "png").unwrap();
    let cam = Vec3::new(0.0, 3.0, 6.0);
    let mut s = empty(Camera::look_at(cam, Vec3::new(0.0, 1.0, 0.0), 40.0));
    // The sun from behind the camera, so shadows fall behind the picture.
    s.sky.sun_azimuth = 0.0;
    s.sky.sun_elevation = 45.0;
    add(&mut s, Shape::Ground, Transform::default(), matte([0.8; 3]));
    // A 2×2 quad standing on the ground, facing the camera.
    let pic = s.add(
        ObjectKind::Picture(crate::scene::PictureSpec {
            asset: name,
            aspect: 1.0,
        }),
        place(Vec3::new(0.0, 1.0, 0.0), 1.0),
        matte([0.1, 0.9, 0.1]),
    );
    let t = Tracer::new(&s, (64, 64));
    let toward = |p: Vec3| Ray {
        o: cam,
        d: (p - cam).normalize(),
    };
    let down = |x: f32, z: f32| Ray {
        o: Vec3::new(x, 5.0, z),
        d: Vec3::NEG_Y,
    };
    let sum = |c: Rgb| c[0] + c[1] + c[2];

    // Through the clear left half: the ground beyond, as if the picture weren't there.
    let left = t.shade(&toward(Vec3::new(-0.5, 1.0, 0.0)), 0);
    let mut bare = s.clone();
    bare.get_mut(pic).unwrap().visible = false;
    let bare_t = Tracer::new(&bare, (64, 64));
    let ground = bare_t.shade(&toward(Vec3::new(-0.5, 1.0, 0.0)), 0);
    assert!(
        (0..3).all(|i| (left[i] - ground[i]).abs() < 1e-5),
        "{left:?} vs ground {ground:?}"
    );
    // Through the right half: the picture's red, not the material's green.
    let right = t.shade(&toward(Vec3::new(0.5, 1.0, 0.0)), 0);
    assert!(is_red(right), "{right:?}");
    // Behind it: the clear half casts no shadow, the opaque half does.
    let lit = sum(t.shade(&down(-0.5, -1.0), 0));
    let shade = sum(t.shade(&down(0.5, -1.0), 0));
    assert!(shade < 0.6 * lit, "shadow {shade} vs lit {lit}");
    let bare_lit = sum(bare_t.shade(&down(-0.5, -1.0), 0));
    assert!((lit - bare_lit).abs() < 1e-5, "{lit} vs {bare_lit}");
}

/// R34: a picture is a two-sided card. In the default scene the sun is
/// behind a picture that faces the camera, and it is lit as if in front.
#[test]
fn picture_lit_from_either_side() {
    crate::io::assets::test_dir();
    let px: Vec<u8> = [200u8, 200, 200, 255].repeat(16);
    let name = crate::io::assets::put(&crate::io::png::encode_png(4, 4, &px), "png").unwrap();
    let mut s = crate::scene::new_scene();
    // The picture stands where the default ball was, facing the camera.
    s.objects
        .retain(|o| o.kind == ObjectKind::Shape(Shape::Ground));
    s.add(
        ObjectKind::Picture(crate::scene::PictureSpec {
            asset: name,
            aspect: 1.0,
        }),
        place(Vec3::new(0.0, 1.0, 0.0), 1.0),
        Material {
            gloss: 0.0,
            ..Material::default()
        },
    );
    let at = |az: f32| {
        let mut s = s.clone();
        s.sky.sun_azimuth = az;
        let t = Tracer::new(&s, (64, 64));
        let cam = s.camera.pos;
        let c = t.shade(
            &Ray {
                o: cam,
                d: (Vec3::new(0.0, 1.0, 0.0) - cam).normalize(),
            },
            0,
        );
        c[0] + c[1] + c[2]
    };
    let behind = at(crate::scene::new_scene().sky.sun_azimuth);
    assert!(
        SkyShade::new(&s.sky).sun_dir().z < -0.3,
        "the default sun is behind"
    );
    let front = at(45.0);
    assert!(behind >= 0.7 * front, "behind {behind} vs front {front}");
}

#[test]
fn missing_asset_renders_nothing() {
    crate::io::assets::test_dir();
    let kind = ObjectKind::Logo(crate::scene::LogoSpec {
        asset: "0000000000000000-1.svg".into(),
        depth: 0.3,
        front: crate::scene::Bevel {
            style: crate::scene::BevelStyle::Round,
            size: 0.04,
        },
        back: crate::scene::Bevel {
            style: crate::scene::BevelStyle::Flat,
            size: 0.0,
        },
    });
    assert!(crate::geom::geom_of(&kind).is_none());
    let mut s = empty(Camera::look_at(Vec3::new(0.0, 0.0, 5.0), Vec3::ZERO, 40.0));
    assert!(!crate::geom::missing_assets(&s));
    add(&mut s, Shape::Sphere, Transform::default(), matte(RED));
    s.add(kind, Transform::default(), matte(RED));
    assert!(crate::geom::missing_assets(&s));
    let t = Tracer::new(&s, (8, 8));
    assert_eq!(t.objs.len(), 1, "only the sphere");
}

#[test]
fn text_render_is_deterministic() {
    let mut s = empty(Camera::look_at(
        Vec3::new(0.5, 1.5, 4.0),
        Vec3::new(0.0, 0.4, 0.0),
        45.0,
    ));
    add(&mut s, Shape::Ground, Transform::default(), matte(GREY));
    s.add(
        text("Saf3D"),
        place(Vec3::new(0.0, 0.45, 0.0), 1.0),
        preset("Gold").unwrap(),
    );
    let a = quick(&s, (64, 36), Quality::Good);
    let b = quick(&s, (64, 36), Quality::Good);
    assert!(a.rgba == b.rgba);
    let one = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap();
    let c = one.install(|| quick(&s, (64, 36), Quality::Good));
    assert!(a.rgba == c.rgba, "differs with one thread");
    let distinct: std::collections::HashSet<&[u8]> = a.rgba.chunks(4).collect();
    assert!(distinct.len() > 50);
    // The text shows: hiding it changes the picture.
    let id = s.objects.last().unwrap().id;
    s.get_mut(id).unwrap().visible = false;
    assert!(quick(&s, (64, 36), Quality::Good).rgba != a.rgba);
}

/// The reference scene plus a Gold "Saf3D" with a Round bevel.
fn text_reference() -> Scene {
    let mut s = reference_scene();
    let spec = crate::scene::TextSpec {
        text: "Saf3D".into(),
        front: crate::scene::Bevel {
            style: crate::scene::BevelStyle::Round,
            size: 0.04,
        },
        ..crate::scene::TextSpec::default()
    };
    s.add(
        ObjectKind::Text(spec),
        place(Vec3::new(0.0, 0.5, 2.6), 1.0),
        preset("Gold").unwrap(),
    );
    s
}

#[test]
#[ignore]
fn text_scene_speed() {
    let s = text_reference();
    // Geometry is built once and cached; time it apart from the render.
    let start = Instant::now();
    crate::geom::geom_of(&s.objects.last().unwrap().kind).expect("text geometry");
    let build = start.elapsed();
    let start = Instant::now();
    let f = quick(&s, (1920, 1080), Quality::Good);
    let took = start.elapsed();
    eprintln!("text scene 1920x1080 Good: geometry {build:?}, render {took:?}");
    assert!(f.done);
    assert!(build + took < Duration::from_secs(30), "took {took:?}");
}

// ---- Terrains -------------------------------------------------------------------

/// A terrain object over `h` (kept as an asset), with `look`.
fn terrain_kind(h: &crate::terrain::Heights, look: crate::scene::TerrainLook) -> ObjectKind {
    crate::io::assets::test_dir();
    let asset = crate::terrain::keep(h).expect("heights kept");
    let mut spec = crate::scene::TerrainSpec::new(asset, h.res);
    spec.look = look;
    ObjectKind::Terrain(spec)
}

/// Flats, cliffs and peaks as three plain colours.
fn band_look(flats: Rgb, cliffs: Rgb, peaks: Rgb) -> crate::scene::TerrainLook {
    crate::scene::TerrainLook {
        flats: matte(flats),
        cliffs: matte(cliffs),
        peaks: matte(peaks),
        cliff_slope: 35.0,
        snow_line: 0.75,
    }
}

#[test]
fn terrain_bands() {
    // x < -1/3: low flat at 0.1; then a steep ramp to 0.9; x > 1/3: a high
    // plateau at 0.9.
    let res = 64;
    let mut h = crate::terrain::Heights::flat(res, 0.0);
    for j in 0..res {
        for i in 0..res {
            let x = -1.0 + 2.0 * i as f32 / (res - 1) as f32;
            let t = ((x + 1.0 / 3.0) * 1.5).clamp(0.0, 1.0);
            h.h[(j * res + i) as usize] = 0.1 + 0.8 * t;
        }
    }
    let (flats, cliffs, peaks) = ([0.1, 0.6, 0.1], [0.5, 0.3, 0.1], [0.9, 0.9, 1.0]);
    let mut s = empty(Camera::look_at(
        Vec3::new(0.0, 2.6, 2.6),
        Vec3::new(0.0, 0.3, 0.0),
        42.0,
    ));
    s.sky.sun_azimuth = 0.0;
    s.sky.sun_elevation = 60.0;
    let id = s.add(
        terrain_kind(&h, band_look([1.0; 3], [1.0; 3], [1.0; 3])),
        Transform::default(),
        matte(RED),
    );
    let (w, hh) = (32, 32);
    // The light each pixel gets, from an all-white look…
    let white = image(&s, w, hh);
    let ObjectKind::Terrain(spec) = &mut s.get_mut(id).unwrap().kind else {
        unreachable!()
    };
    spec.look = band_look(flats, cliffs, peaks);
    // …divides out of the banded picture, leaving the surface colour.
    let banded = image(&s, w, hh);
    let t = Tracer::new(&s, (w, hh));
    let mut seen = [0; 4];
    for y in 0..hh {
        for x in 0..w {
            let ray = t.camera_ray(x as f32 + 0.5, y as f32 + 0.5);
            let Some((_, hit, _)) = t.nearest(&ray) else {
                continue;
            };
            let p = hit.local;
            let (k, want) = if (p.z - 1.0).abs() < 1e-3 && p.y > 0.02 && p.x.abs() < 0.95 {
                (3, cliffs) // the front side
            } else if p.z.abs() > 0.9 || p.x.abs() > 0.9 || hit.n.y <= 0.0 {
                continue; // near a side
            } else if p.x < -0.5 {
                (0, flats)
            } else if p.x.abs() < 0.2 {
                (1, cliffs)
            } else if p.x > 0.5 {
                (2, peaks)
            } else {
                continue;
            };
            let i = (y * w + x) as usize;
            let got: Rgb = std::array::from_fn(|c| banded[i][c] / white[i][c].max(1e-6));
            for c in 0..3 {
                assert!(
                    (got[c] - want[c]).abs() <= 0.1,
                    "pixel ({x}, {y}) at {p}: {got:?}, want {want:?}"
                );
            }
            seen[k] += 1;
        }
    }
    assert!(seen.iter().all(|n| *n >= 4), "pixels per band {seen:?}");
}

#[test]
fn lattice_bands_use_abs_height() {
    // A flat plateau seen from above and from below: both faces take the
    // band of |y| (peaks at 0.9, flats at 0.1), never a cliff.
    let (flats, cliffs, peaks) = ([0.1, 0.6, 0.1], [0.5, 0.3, 0.1], [0.9, 0.9, 1.0]);
    for (level, want, name) in [(0.9, peaks, "peaks"), (0.1, flats, "flats")] {
        let h = crate::terrain::Heights::flat(32, level);
        let mut kind = terrain_kind(&h, band_look([1.0; 3], [1.0; 3], [1.0; 3]));
        let ObjectKind::Terrain(spec) = &mut kind else {
            unreachable!()
        };
        spec.symmetric = true;
        let mut s = empty(Camera::look_at(Vec3::new(0.0, 0.0, 4.0), Vec3::ZERO, 40.0));
        s.sky.sun_azimuth = 0.0;
        s.sky.sun_elevation = 60.0;
        let id = s.add(kind, Transform::default(), matte(RED));
        // Camera above, then below, looking at the middle.
        for (y, side) in [(2.5, 1.0), (-2.5, -1.0)] {
            s.camera = Camera::look_at(Vec3::new(0.0, y, 0.5), Vec3::ZERO, 40.0);
            let (w, hh) = (24, 24);
            let ObjectKind::Terrain(spec) = &mut s.get_mut(id).unwrap().kind else {
                unreachable!()
            };
            spec.look = band_look([1.0; 3], [1.0; 3], [1.0; 3]);
            let white = image(&s, w, hh);
            let ObjectKind::Terrain(spec) = &mut s.get_mut(id).unwrap().kind else {
                unreachable!()
            };
            spec.look = band_look(flats, cliffs, peaks);
            let banded = image(&s, w, hh);
            let t = Tracer::new(&s, (w, hh));
            let mut seen = 0;
            for py in 0..hh {
                for px in 0..w {
                    let ray = t.camera_ray(px as f32 + 0.5, py as f32 + 0.5);
                    let Some((_, hit, _)) = t.nearest(&ray) else {
                        continue;
                    };
                    let p = hit.local;
                    if p.x.abs() > 0.9 || p.z.abs() > 0.9 || p.y * side <= 0.0 {
                        continue;
                    }
                    let i = (py * w + px) as usize;
                    let got: Rgb = std::array::from_fn(|c| banded[i][c] / white[i][c].max(1e-6));
                    for c in 0..3 {
                        assert!(
                            (got[c] - want[c]).abs() <= 0.1,
                            "{name} side {side} at {p}: {got:?}, want {want:?}"
                        );
                    }
                    seen += 1;
                }
            }
            assert!(seen >= 20, "{name} side {side}: {seen} pixels");
        }
    }
}

#[test]
fn missing_terrain_asset() {
    crate::io::assets::test_dir();
    let spec = crate::scene::TerrainSpec::new("0000000000000000-1.png".into(), 64);
    let kind = ObjectKind::Terrain(spec);
    assert!(crate::geom::geom_of(&kind).is_none());
    let mut s = empty(Camera::look_at(Vec3::new(0.0, 0.0, 5.0), Vec3::ZERO, 40.0));
    add(&mut s, Shape::Sphere, Transform::default(), matte(RED));
    assert!(!crate::geom::missing_terrain(&s));
    s.add(kind, Transform::default(), matte(RED));
    assert!(crate::geom::missing_terrain(&s));
    assert!(crate::geom::missing_assets(&s));
    let t = Tracer::new(&s, (8, 8));
    assert_eq!(t.objs.len(), 1, "only the sphere");
    // A missing logo isn't a missing terrain.
    let mut s = empty(Camera::look_at(Vec3::new(0.0, 0.0, 5.0), Vec3::ZERO, 40.0));
    s.add(
        ObjectKind::Picture(crate::scene::PictureSpec {
            asset: "0000000000000000-1.png".into(),
            aspect: 1.0,
        }),
        Transform::default(),
        matte(RED),
    );
    assert!(crate::geom::missing_assets(&s) && !crate::geom::missing_terrain(&s));
}

#[test]
fn terrain_render_deterministic() {
    let mut s = empty(Camera::look_at(
        Vec3::new(0.0, 2.5, 4.5),
        Vec3::new(0.0, 0.5, 0.0),
        45.0,
    ));
    add(&mut s, Shape::Ground, Transform::default(), matte(GREY));
    let h = crate::terrain::generate::generate(crate::terrain::Style::Mountains, 64, 0.5, 3);
    s.add(
        terrain_kind(&h, crate::scene::TerrainLook::default()),
        Transform {
            size: Vec3::new(2.0, 1.0, 2.0),
            ..Transform::default()
        },
        matte(RED),
    );
    let a = quick(&s, (64, 36), Quality::Good);
    let b = quick(&s, (64, 36), Quality::Good);
    assert!(a.rgba == b.rgba);
    let one = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap();
    let c = one.install(|| quick(&s, (64, 36), Quality::Good));
    assert!(a.rgba == c.rgba, "differs with one thread");
    let distinct: std::collections::HashSet<&[u8]> = a.rgba.chunks(4).collect();
    assert!(distinct.len() > 50);
    // The terrain shows: hiding it changes the picture.
    let id = s.objects.last().unwrap().id;
    s.get_mut(id).unwrap().visible = false;
    assert!(quick(&s, (64, 36), Quality::Good).rgba != a.rgba);
}

/// The reference scene plus a 512 Mountains terrain, 20 × 4 × 20, as a
/// backdrop behind the shapes. `cargo test --release terrain_scene_speed
/// -- --ignored --nocapture`.
#[test]
#[ignore]
fn terrain_scene_speed() {
    let mut s = reference_scene();
    let h = crate::terrain::generate::generate(crate::terrain::Style::Mountains, 512, 0.5, 1);
    s.add(
        terrain_kind(&h, crate::scene::TerrainLook::default()),
        Transform {
            pos: Vec3::new(0.0, 0.0, -12.0),
            size: Vec3::new(10.0, 4.0, 10.0),
            ..Transform::default()
        },
        matte(RED),
    );
    // Geometry (mesh, then BVH) is built once and cached; time it apart.
    let start = Instant::now();
    let Some(crate::geom::Geom::Mesh(m)) = crate::geom::geom_of(&s.objects.last().unwrap().kind)
    else {
        panic!("terrain is a mesh")
    };
    let mesh = start.elapsed();
    let start = Instant::now();
    m.bvh();
    let bvh = start.elapsed();
    let start = Instant::now();
    let f = quick(&s, (1920, 1080), Quality::Good);
    let took = start.elapsed();
    eprintln!(
        "terrain scene 1920x1080 Good: mesh {mesh:?} ({} tris), bvh {bvh:?}, render {took:?}",
        m.mesh.tri.len()
    );
    assert!(f.done);
    assert!(mesh + bvh + took < Duration::from_secs(30), "took {took:?}");
}

/// The stage 3 terrain scene (`terrain_scene_speed`'s), built from
/// `generate(..)` so it is the same every run.
fn terrain_scene() -> Scene {
    let mut s = reference_scene();
    let h = crate::terrain::generate::generate(crate::terrain::Style::Mountains, 512, 0.5, 1);
    s.add(
        terrain_kind(&h, crate::scene::TerrainLook::default()),
        Transform {
            pos: Vec3::new(0.0, 0.0, -12.0),
            size: Vec3::new(10.0, 4.0, 10.0),
            ..Transform::default()
        },
        matte(RED),
    );
    s
}

/// With every new switch off, renders match stage 3 (main b592e85) pixel
/// for pixel.
#[test]
fn defaults_render_identical() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    for (file, s) in [
        ("ref64.png", reference_scene()),
        ("terrain64.png", terrain_scene()),
    ] {
        let f = quick(&s, (64, 36), Quality::Good);
        let png = crate::io::png::encode_png(64, 36, &f.rgba);
        let want = std::fs::read(dir.join(file)).expect("fixture");
        let (w, h, px) = crate::io::png::decode_png(&want).expect("fixture decodes");
        assert_eq!((w, h), (64, 36), "{file}");
        assert!(px == f.rgba, "{file} differs from stage 3");
        assert!(png == want, "{file} PNG bytes differ");
    }
}

// ---- Lights: spot, square, area, gels ------------------------------------------

/// Point lights over a gloss ball, a box and the ground; one has a shadow
/// softness and a gel, which a point light ignores with the effects off.
fn point_lights_scene() -> Scene {
    let mut s = empty(Camera::look_at(
        Vec3::new(0.0, 3.0, 7.0),
        Vec3::new(0.0, 0.5, 0.0),
        45.0,
    ));
    s.sky.sun_strength = 0.3;
    add(&mut s, Shape::Ground, Transform::default(), matte(GREY));
    let mut shiny = matte([0.6, 0.6, 0.7]);
    shiny.gloss = 0.6;
    add(
        &mut s,
        Shape::Sphere,
        place(Vec3::new(-1.0, 1.0, 0.0), 1.0),
        shiny,
    );
    add(
        &mut s,
        Shape::Cube,
        place(Vec3::new(1.5, 0.5, 0.5), 0.5),
        matte(RED),
    );
    let mut warm = crate::scene::Lamp::point([1.0, 0.7, 0.4], 3.0, 4.0);
    warm.shadow_softness = 0.8;
    warm.gel = Some(crate::scene::Gel {
        pattern: Pattern::Checker,
        scale: 0.3,
    });
    s.add(
        ObjectKind::Light(warm),
        place(Vec3::new(1.0, 3.0, 2.0), 1.0),
        matte(GREY),
    );
    s.add(
        ObjectKind::Light(crate::scene::Lamp::point([0.4, 0.6, 1.0], 2.0, 6.0)),
        place(Vec3::new(-3.0, 2.0, -1.0), 1.0),
        matte(GREY),
    );
    s
}

/// A point light renders as in stage 3, pixel for pixel, even with a
/// shadow softness and a gel set (both need Soft shadows or another shape).
#[test]
fn point_light_unchanged() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/point64.png");
    let f = quick(&point_lights_scene(), (64, 36), Quality::Good);
    let png = crate::io::png::encode_png(64, 36, &f.rgba);
    let want = std::fs::read(&path).expect("fixture");
    let (_, _, px) = crate::io::png::decode_png(&want).expect("fixture decodes");
    assert!(px == f.rgba, "point lights differ from stage 3");
    assert!(png == want, "PNG bytes differ");
}

/// A dark scene (no sun, no ambient) with a grey ground and `lamp` at `at`.
fn lamp_scene(lamp: crate::scene::Lamp, at: Transform) -> Scene {
    let mut s = empty(Camera::look_at(Vec3::new(0.0, 5.0, 8.0), Vec3::ZERO, 45.0));
    s.sky.sun_strength = 0.0;
    s.sky.ambient = 0.0;
    add(&mut s, Shape::Ground, Transform::default(), matte(GREY));
    s.add(ObjectKind::Light(lamp), at, matte(GREY));
    s
}

fn lamp_with(shape: crate::scene::LampShape) -> crate::scene::Lamp {
    crate::scene::Lamp {
        shape,
        ..crate::scene::Lamp::point([1.0; 3], 4.0, 10.0)
    }
}

/// The light on the ground at (x, z), seen from just above (under any
/// card), with the light grid of `samples`' quality.
fn ground_light(t: &Tracer, x: f32, z: f32, samples: u32) -> Rgb {
    let ray = Ray {
        o: Vec3::new(x, 1.0, z),
        d: Vec3::NEG_Y,
    };
    t.shade_with(&ray, Ctx::new(3, 5, 0, samples))
}

fn sum(c: Rgb) -> f32 {
    c[0] + c[1] + c[2]
}

#[test]
fn spot_lights_inside_cone_only() {
    use crate::scene::LampShape;
    let spot = LampShape::Spot {
        cone: 45.0,
        softness: 0.2,
    };
    let s = lamp_scene(lamp_with(spot), place(Vec3::new(0.0, 4.0, 0.0), 1.0));
    let t = Tracer::new(&s, (8, 8));
    // Edge of the cone 4 below: 4·tan(22.5°) ≈ 1.66.
    let centre = sum(ground_light(&t, 0.0, 0.0, 1));
    let near = sum(ground_light(&t, 0.0, 1.0, 1));
    assert!(centre > 0.1 && near > 0.1, "{centre} {near}");
    for (x, z) in [(2.2, 0.0), (0.0, -2.5), (-1.8, 1.8), (5.0, 0.0)] {
        assert_eq!(sum(ground_light(&t, x, z, 1)), 0.0, "lit at {x},{z}");
    }
    // Softness fades the rim: the inner 80% of the half-angle is full.
    let rim = sum(ground_light(&t, 4.0 * 21.0f32.to_radians().tan(), 0.0, 1));
    assert!(rim > 0.0 && rim < 0.6 * near, "rim {rim} vs {near}");
    // A point light the same lights all of these.
    let p = lamp_scene(
        lamp_with(LampShape::Point),
        place(Vec3::new(0.0, 4.0, 0.0), 1.0),
    );
    let tp = Tracer::new(&p, (8, 8));
    assert!(sum(ground_light(&tp, 2.2, 0.0, 1)) > 0.1);
    // Turned, it lights where its −y now points, not below.
    let turned = Transform {
        pos: Vec3::new(0.0, 4.0, 0.0),
        turn: Vec3::new(40.0, 0.0, 0.0),
        size: Vec3::ONE,
    };
    let s = lamp_scene(lamp_with(spot), turned.clone());
    let down = -(turned.matrix().y_axis.truncate().normalize());
    let hit = Vec3::new(0.0, 4.0, 0.0) + down * (4.0 / -down.y);
    let t = Tracer::new(&s, (8, 8));
    assert!(sum(ground_light(&t, hit.x, hit.z, 1)) > 0.05);
    assert_eq!(sum(ground_light(&t, 0.0, 0.0, 1)), 0.0);
}

#[test]
fn square_spot_has_square_footprint() {
    use crate::scene::LampShape;
    let at = place(Vec3::new(0.0, 4.0, 0.0), 1.0);
    let square = LampShape::Square {
        cone: 45.0,
        softness: 0.0,
    };
    let round = LampShape::Spot {
        cone: 45.0,
        softness: 0.0,
    };
    let sq = Tracer::new(&lamp_scene(lamp_with(square), at.clone()), (8, 8));
    let rd = Tracer::new(&lamp_scene(lamp_with(round), at.clone()), (8, 8));
    // Half-width 4·tan(22.5°) ≈ 1.66 along x and z: the corners of the
    // square are lit, outside the round spot's circle.
    for (x, z) in [(1.4, 1.4), (-1.4, 1.4), (1.5, -1.5), (-1.5, -1.5)] {
        assert!(
            sum(ground_light(&sq, x, z, 1)) > 0.05,
            "square dark at {x},{z}"
        );
        assert_eq!(sum(ground_light(&rd, x, z, 1)), 0.0, "round lit at {x},{z}");
    }
    // Both are dark past the edge along an axis, and lit inside it.
    for (x, z) in [(1.9, 0.0), (0.0, -1.9)] {
        assert_eq!(sum(ground_light(&sq, x, z, 1)), 0.0);
    }
    assert!(sum(ground_light(&sq, 1.5, 0.0, 1)) > 0.05);
    // Turned 45° about y, the corners are now along the axes.
    let turned = Transform {
        turn: Vec3::new(0.0, 45.0, 0.0),
        ..at
    };
    let tt = Tracer::new(&lamp_scene(lamp_with(square), turned), (8, 8));
    assert_eq!(sum(ground_light(&tt, 1.5, 1.5, 1)), 0.0);
    assert!(sum(ground_light(&tt, 2.0, 0.0, 1)) > 0.05);
}

/// Width of the penumbra an area light `w` wide casts past an edge at
/// x = 0, halfway down to the ground: x from 10% to 90% lit.
fn penumbra(w: f32) -> f32 {
    use crate::scene::LampShape;
    let at = place(Vec3::new(0.0, 3.0, 0.0), 1.0);
    let lamp = lamp_with(LampShape::Area {
        width: w,
        height: w,
    });
    let open = lamp_scene(lamp.clone(), at);
    let mut shut = open.clone();
    // A card over x < 0 at y = 1.5.
    add(
        &mut shut,
        Shape::Square,
        Transform {
            pos: Vec3::new(-4.0, 1.5, 0.0),
            size: Vec3::new(4.0, 1.0, 4.0),
            ..Transform::default()
        },
        matte(GREY),
    );
    let (to, ts) = (Tracer::new(&open, (8, 8)), Tracer::new(&shut, (8, 8)));
    let (mut lo, mut hi) = (None, None);
    for i in 0..=200 {
        let x = -2.5 + i as f32 * 0.025;
        let f = sum(ground_light(&ts, x, 0.0, 16)) / sum(ground_light(&to, x, 0.0, 16));
        if lo.is_none() && f >= 0.1 {
            lo = Some(x);
        }
        if hi.is_none() && f >= 0.9 {
            hi = Some(x);
        }
    }
    hi.expect("lit") - lo.expect("lit")
}

#[test]
fn area_light_soft_shadow_edge() {
    let small = penumbra(0.5);
    let big = penumbra(2.0);
    assert!(small > 0.1, "small {small}");
    // Geometry gives a penumbra as wide as the light here (×0.8 for 10–90%).
    assert!(big > small + 0.6, "small {small}, big {big}");
    // An area light shines only down.
    use crate::scene::LampShape;
    let mut s = lamp_scene(
        lamp_with(LampShape::AREA),
        place(Vec3::new(0.0, 3.0, 0.0), 1.0),
    );
    let ceiling = add(
        &mut s,
        Shape::Square,
        place(Vec3::new(0.0, 4.0, 0.0), 3.0),
        matte(GREY),
    );
    let t = Tracer::new(&s, (8, 8));
    let up = t.shade_with(
        &Ray {
            o: Vec3::new(0.0, 3.5, 0.0),
            d: Vec3::Y,
        },
        Ctx::new(0, 0, 0, 1),
    );
    assert_eq!(sum(up), 0.0, "ceiling {ceiling} lit from below");
    assert!(sum(ground_light(&t, 0.0, 0.0, 1)) > 0.1);
}

#[test]
fn gel_tints_footprint() {
    use crate::scene::{Gel, LampShape};
    let at = place(Vec3::new(0.0, 4.0, 0.0), 1.0);
    let spot = LampShape::Spot {
        cone: 90.0,
        softness: 0.0,
    };
    let mut lamp = lamp_with(spot);
    lamp.colour = [1.0, 0.5, 0.25];
    let plain = Tracer::new(&lamp_scene(lamp.clone(), at.clone()), (8, 8));
    lamp.gel = Some(Gel {
        pattern: Pattern::Checker,
        scale: 0.25,
    });
    let gel = Tracer::new(&lamp_scene(lamp.clone(), at.clone()), (8, 8));
    // Checker cells 0.25 wide on the y = −1 plane: 1 unit on the ground 4 below.
    let (mut lit, mut dark) = (0, 0);
    for i in 0..16 {
        let (x, z) = (-1.75 + (i % 4) as f32, -1.75 + (i / 4) as f32);
        let (p, g) = (ground_light(&plain, x, z, 1), ground_light(&gel, x, z, 1));
        assert!(sum(p) > 0.05);
        if sum(g) < 1e-6 {
            dark += 1;
        } else {
            lit += 1;
            // Lit cells keep the lamp's colour.
            assert!((g[0] - p[0]).abs() < 1e-4 && (g[1] / g[0] - 0.5).abs() < 1e-3);
        }
    }
    assert_eq!((lit, dark), (8, 8), "a checker's cells");
    // A gel scale scales the pattern: at 1.0 one cell covers the middle.
    lamp.gel = Some(Gel {
        pattern: Pattern::Checker,
        scale: 1.0,
    });
    let big = Tracer::new(&lamp_scene(lamp, at), (8, 8));
    let centre: Vec<bool> = [(-0.5, -0.5), (0.5, -0.5), (-0.5, 0.5), (0.5, 0.5)]
        .iter()
        .map(|(x, z)| sum(ground_light(&big, *x, *z, 1)) > 0.0)
        .collect();
    assert!(centre.iter().filter(|l| **l).count() == 2, "{centre:?}");
}

#[test]
fn soft_shadows_effect_softens_point_lights() {
    use crate::scene::LampShape;
    let at = place(Vec3::new(0.0, 3.0, 0.0), 1.0);
    let mut lamp = lamp_with(LampShape::Point);
    lamp.shadow_softness = 1.0;
    let mut s = lamp_scene(lamp, at);
    add(
        &mut s,
        Shape::Square,
        Transform {
            pos: Vec3::new(-4.0, 1.5, 0.0),
            size: Vec3::new(4.0, 1.0, 4.0),
            ..Transform::default()
        },
        matte(GREY),
    );
    // Off: a hard edge at x = 0.
    let hard = Tracer::new(&s, (8, 8));
    assert_eq!(sum(ground_light(&hard, -0.1, 0.0, 16)), 0.0);
    s.effects.soft_shadows = true;
    let soft = Tracer::new(&s, (8, 8));
    let edge = sum(ground_light(&soft, -0.1, 0.0, 16));
    let lit = sum(ground_light(&soft, 1.0, 0.0, 16));
    assert!(edge > 0.0 && edge < lit, "edge {edge}, lit {lit}");
    assert_eq!(sum(ground_light(&soft, -1.0, 0.0, 16)), 0.0);
}

/// A spot in a turned group points along the group's turn of its −y.
#[test]
fn spot_in_turned_group_follows_group() {
    use crate::scene::LampShape;
    let mut s = lamp_scene(
        lamp_with(LampShape::SPOT),
        place(Vec3::new(0.0, 4.0, 0.0), 1.0),
    );
    let lamp = s.objects.last().unwrap().id;
    // The group sits at the origin, tipped 40° about x; the spot's own
    // place is 4 up inside it.
    let g = s.add(
        ObjectKind::Group,
        Transform {
            turn: Vec3::new(40.0, 0.0, 0.0),
            ..Transform::default()
        },
        matte(GREY),
    );
    s.get_mut(lamp).unwrap().parent = Some(g);
    let world = s.layout().world[s.objects.iter().position(|o| o.id == lamp).unwrap()];
    let pos = world.w_axis.truncate();
    let down = -(world.y_axis.truncate().normalize());
    assert!(down.z.abs() > 0.5, "the group tips the spot: {down:?}");
    let hit = pos + down * (pos.y / -down.y);
    let t = Tracer::new(&s, (8, 8));
    assert!(
        sum(ground_light(&t, hit.x, hit.z, 1)) > 0.05,
        "dark at {hit:?}"
    );
    // Straight below the light is outside the cone.
    assert_eq!(sum(ground_light(&t, pos.x, pos.z, 1)), 0.0);
}

#[test]
fn light_grid_follows_quality() {
    let grid = |q: Quality| Ctx::new(0, 0, 0, q.samples()).grid;
    assert_eq!(
        [
            grid(Quality::Draft),
            grid(Quality::Good),
            grid(Quality::Best)
        ],
        [2, 3, 4]
    );
}

// ---- Effects: soft sun, blurred mirrors, depth blur, sky light -------------------

/// Every effect's number away from its default, but every switch off, and
/// a mirror blur on every material: renders exactly as with no effects.
#[test]
fn effects_off_identical() {
    let plain = reference_scene();
    let mut s = plain.clone();
    s.effects = crate::scene::Effects {
        sun_size: 7.0,
        aperture: 1.0,
        focus: 2.0,
        sky_light_amount: 1.0,
        ..Default::default()
    };
    for o in &mut s.objects {
        o.material.blur = 0.8;
    }
    let a = quick(&plain, (64, 36), Quality::Good);
    let b = quick(&s, (64, 36), Quality::Good);
    assert!(a.rgba == b.rgba, "an effect that is off changed the render");
}

/// No sun light, a grey ground and the sun straight overhead; a card over
/// x < 0 at y = 1.5 shades the ground.
fn sun_card_scene(sun_size: f32, soft: bool) -> Scene {
    let mut s = empty(Camera::look_at(Vec3::new(0.0, 5.0, 8.0), Vec3::ZERO, 45.0));
    s.sky.ambient = 0.0;
    s.sky.sun_elevation = 90.0;
    s.sky.sun_strength = 1.0;
    add(&mut s, Shape::Ground, Transform::default(), matte(GREY));
    add(
        &mut s,
        Shape::Square,
        Transform {
            pos: Vec3::new(-4.0, 1.5, 0.0),
            size: Vec3::new(4.0, 1.0, 4.0),
            ..Transform::default()
        },
        matte(GREY),
    );
    s.effects.soft_shadows = soft;
    s.effects.sun_size = sun_size;
    s
}

#[test]
fn soft_sun_shadow_has_penumbra() {
    let hard = Tracer::new(&sun_card_scene(10.0, false), (8, 8));
    let lit = sum(ground_light(&hard, 1.0, 0.0, 16));
    assert!(lit > 0.1, "{lit}");
    // Off: a hard edge at x = 0.
    assert_eq!(sum(ground_light(&hard, -0.05, 0.0, 16)), 0.0);
    assert_eq!(sum(ground_light(&hard, 0.05, 0.0, 16)), lit);
    // On, a 10° sun 1.5 above: a penumbra about 1.5·2·tan 5° ≈ 0.26 wide.
    let soft = Tracer::new(&sun_card_scene(10.0, true), (8, 8));
    let inside = sum(ground_light(&soft, -0.05, 0.0, 16));
    let outside = sum(ground_light(&soft, 0.05, 0.0, 16));
    assert!(
        inside > 0.05 * lit && inside < outside && outside < 0.95 * lit,
        "inside {inside}, outside {outside}, lit {lit}"
    );
    assert_eq!(sum(ground_light(&soft, -0.5, 0.0, 16)), 0.0);
    // (Just under full: the disc's edge comes in a little aslant.)
    let clear = sum(ground_light(&soft, 0.5, 0.0, 16));
    assert!(clear <= lit && clear > 0.99 * lit, "{clear} {lit}");
    // A bigger sun, a wider penumbra.
    let big = Tracer::new(&sun_card_scene(40.0, true), (8, 8));
    assert!(sum(ground_light(&big, -0.3, 0.0, 16)) > 0.0);
    assert_eq!(sum(ground_light(&soft, -0.3, 0.0, 16)), 0.0);
}

/// Mean and variance of the brightness of the pixels that see object `id`.
fn spread_on(s: &Scene, id: u64, w: u32, h: u32, samples: u32) -> (f32, f32) {
    let t = Tracer::new(s, (w, h));
    let mut v = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let ray = t.camera_ray(x as f32 + 0.5, y as f32 + 0.5);
            if t.nearest_hit(&ray).map(|(i, _)| i) == Some(id) {
                v.push(sum(t.pixel(x, y, samples)));
            }
        }
    }
    assert!(v.len() > (w * h / 4) as usize, "{} pixels", v.len());
    let mean = v.iter().sum::<f32>() / v.len() as f32;
    let var = v.iter().map(|b| (b - mean).powi(2)).sum::<f32>() / v.len() as f32;
    (mean, var)
}

/// Black and white checks `cell` across (as a share of the shape's local
/// size), lit only by ambient.
fn checks(cell: f32) -> Material {
    Material {
        colour: [0.02; 3],
        colour2: [0.9; 3],
        pattern: Pattern::Checker,
        pattern_scale: cell,
        ..matte(GREY)
    }
}

/// A mirror floor of blur `blur` under a wide checker ceiling (checks 3
/// units across, lit by ambient only).
fn mirror_scene(blur: f32, on: bool) -> (Scene, u64) {
    let mut s = empty(Camera::look_at(
        Vec3::new(0.0, 1.5, 4.0),
        Vec3::new(0.0, 0.0, -1.0),
        40.0,
    ));
    s.sky.sun_strength = 0.0;
    s.sky.ambient = 1.0;
    add(
        &mut s,
        Shape::Square,
        place(Vec3::new(0.0, 3.0, 0.0), 200.0),
        checks(0.015),
    );
    let mut m = matte(GREY);
    m.mirror = 1.0;
    m.blur = blur;
    let id = add(&mut s, Shape::Square, place(Vec3::ZERO, 20.0), m);
    s.effects.blurred_reflections = on;
    (s, id)
}

#[test]
fn blurred_mirror_is_smoother() {
    let var = |blur: f32, on: bool| {
        let (s, id) = mirror_scene(blur, on);
        spread_on(&s, id, 40, 30, 16)
    };
    let (m0, sharp) = var(0.0, true);
    let (_, half) = var(0.5, true);
    let (m1, full) = var(1.0, true);
    assert!(
        sharp > 1.5 * half && half > 1.5 * full,
        "{sharp} {half} {full}"
    );
    // Blur spreads the checks; it doesn't brighten or darken them.
    assert!((m0 - m1).abs() < 0.1 * m0, "{m0} {m1}");
    // With the effect off, a blur does nothing.
    assert_eq!(var(1.0, false).1, sharp);
}

/// A checker card standing `dist` in front of the camera, filling the
/// view, focused at 4.
fn focus_scene(dist: f32, cell: f32, on: bool) -> (Scene, u64) {
    let mut s = empty(Camera::look_at(Vec3::ZERO, -Vec3::Z, 40.0));
    s.sky.sun_strength = 0.0;
    s.sky.ambient = 1.0;
    let id = add(
        &mut s,
        Shape::Square,
        Transform {
            pos: Vec3::new(0.0, 0.0, -dist),
            turn: Vec3::new(90.0, 0.0, 0.0),
            size: Vec3::splat(dist),
        },
        checks(cell),
    );
    s.effects.depth_blur = on;
    s.effects.aperture = 1.0;
    s.effects.focus = 4.0;
    (s, id)
}

#[test]
fn depth_blur_sharp_at_focus_soft_away() {
    let var = |dist: f32, cell: f32, on: bool| {
        let (s, id) = focus_scene(dist, cell, on);
        spread_on(&s, id, 48, 32, 16).1
    };
    // At the focus distance the checks stay sharp.
    let (near_off, near_on) = (var(4.0, 0.1, false), var(4.0, 0.1, true));
    assert!(near_on > 0.9 * near_off, "{near_on} vs {near_off}");
    // Far from it they blur: at 30 the lens spreads a point over about
    // 2·0.1·26/4 = 1.3 units, more than a check.
    let (far_off, far_on) = (var(30.0, 0.04, false), var(30.0, 0.04, true));
    assert!(far_on < 0.5 * far_off, "{far_on} vs {far_off}");
}

/// No sun; a block on grey ground, lit by the sky (`on`) or ambient.
fn crevice_scene(on: bool) -> Scene {
    let mut s = empty(Camera::look_at(Vec3::new(0.0, 5.0, 8.0), Vec3::ZERO, 45.0));
    s.sky.sun_strength = 0.0;
    s.sky.ambient = 0.5;
    add(&mut s, Shape::Ground, Transform::default(), matte(GREY));
    add(
        &mut s,
        Shape::Cube,
        place(Vec3::new(0.0, 1.0, 0.0), 1.0),
        matte(GREY),
    );
    s.effects.sky_light = on;
    s.effects.sky_light_amount = 1.0;
    s
}

#[test]
fn sky_light_darkens_crevices() {
    let flat = Tracer::new(&crevice_scene(false), (8, 8));
    let (c, o) = (
        sum(ground_light(&flat, 1.05, 0.0, 16)),
        sum(ground_light(&flat, 8.0, 0.0, 16)),
    );
    assert!(c > 0.0 && (c - o).abs() < 1e-6, "ambient is even: {c} {o}");
    let sky = Tracer::new(&crevice_scene(true), (8, 8));
    let crevice = sum(ground_light(&sky, 1.05, 0.0, 16));
    let open = sum(ground_light(&sky, 8.0, 0.0, 16));
    assert!(open > 0.05, "open ground {open}");
    assert!(crevice < 0.8 * open, "crevice {crevice}, open {open}");
    // The amount scales it.
    let mut half = crevice_scene(true);
    half.effects.sky_light_amount = 0.5;
    let h = sum(ground_light(&Tracer::new(&half, (8, 8)), 8.0, 0.0, 16));
    assert!((h - 0.5 * open).abs() < 1e-4 * open.max(1.0), "{h} {open}");
}

/// The reference scene with every effect on, a little mirror blur on every
/// material, and (if `area`) an area light.
fn effects_scene(area: bool) -> Scene {
    let mut s = reference_scene();
    s.effects = crate::scene::Effects {
        soft_shadows: true,
        blurred_reflections: true,
        depth_blur: true,
        sky_light: true,
        ..Default::default()
    };
    for o in &mut s.objects {
        o.material.blur = 0.3;
    }
    if area {
        s.add(
            ObjectKind::Light(crate::scene::Lamp {
                shape: crate::scene::LampShape::AREA,
                ..crate::scene::Lamp::point([1.0; 3], 3.0, 10.0)
            }),
            place(Vec3::new(0.0, 4.0, 1.0), 1.0),
            matte(GREY),
        );
    }
    s
}

#[test]
fn effects_deterministic() {
    let s = effects_scene(true);
    let on = |n: usize| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(n)
            .build()
            .unwrap()
            .install(|| quick(&s, (64, 36), Quality::Good))
    };
    let (one, eight) = (on(1), on(8));
    assert!(one.rgba == eight.rgba, "differs between 1 and 8 threads");
    // The effects show.
    let plain = quick(&effects_scene(false), (64, 36), Quality::Good);
    let mut off = effects_scene(true);
    off.effects = Default::default();
    assert!(quick(&off, (64, 36), Quality::Good).rgba != one.rgba);
    assert!(plain.rgba != one.rgba);
}

fn timed(s: &Scene) -> Duration {
    let start = Instant::now();
    let f = render(
        s,
        (1920, 1080),
        Quality::Good,
        &AtomicBool::new(false),
        |_| {},
    )
    .expect("not stopped");
    assert!(f.done);
    start.elapsed()
}

#[test]
#[ignore]
fn effects_reference_speed() {
    let took = timed(&effects_scene(false));
    eprintln!("reference, all effects, 1920x1080 Good: {took:?}");
    assert!(took <= Duration::from_secs(120), "took {took:?}");
}

/// The same with an area light added: not gated, for the record.
#[test]
#[ignore]
fn effects_area_light_speed() {
    let took = timed(&effects_scene(true));
    eprintln!("reference, all effects + area light, 1920x1080 Good: {took:?}");
}

/// The sun's disc is direct light: sky light rays that land on it see the
/// sky beside it, so a bright sun leaves no specks.
#[test]
fn sky_light_skips_the_sun_disc() {
    let mut s = crevice_scene(true);
    s.sky.sun_elevation = 90.0;
    s.sky.sun_strength = 5.0;
    let t = Tracer::new(&s, (8, 8));
    let all: Vec<f32> = (0..20_000)
        .map(|i| sum(t.sky_light(Vec3::new(8.0, 0.0, 0.0), Vec3::Y, 0, Ctx::new(i, 7, 0, 16))))
        .collect();
    let mean = all.iter().sum::<f32>() / all.len() as f32;
    let most = all.iter().cloned().fold(0.0, f32::max);
    assert!(most < 1.5 * mean, "most {most}, mean {mean}");
}

// ---- Sky: moon light --------------------------------------------------------

/// Night (the sun at −20°, the moon at +20° the other way): grey ground
/// with a block standing between it and the moon at x = 0.
fn moon_scene(moon: bool, soft: bool) -> Scene {
    let mut s = empty(Camera::look_at(Vec3::new(0.0, 5.0, 8.0), Vec3::ZERO, 45.0));
    s.sky.sun_azimuth = 270.0;
    s.sky.sun_elevation = -20.0;
    s.sky.moon = moon;
    s.sky.ambient = 0.0;
    s.effects.soft_shadows = soft;
    add(&mut s, Shape::Ground, Transform::default(), matte(GREY));
    // The moon is east (+x), 20° up: a tall block at x = 3 shades x = 0.
    add(
        &mut s,
        Shape::Cube,
        Transform {
            pos: Vec3::new(3.0, 2.0, 0.0),
            size: Vec3::new(0.5, 2.0, 0.5),
            ..Transform::default()
        },
        matte(GREY),
    );
    s
}

#[test]
fn moon_lights_the_night() {
    let dark = Tracer::new(&moon_scene(false, false), (8, 8));
    assert!(sum(ground_light(&dark, 0.0, 4.0, 1)) < 1e-6);
    for soft in [false, true] {
        let t = Tracer::new(&moon_scene(true, soft), (8, 8));
        let open = ground_light(&t, 0.0, 4.0, 16);
        // Cool and dim: 0.08 at most, × the ground's grey × cos(70°).
        assert!(open[2] > open[0], "{open:?}");
        assert!(sum(open) > 0.005 && sum(open) < 0.1, "{open:?}");
        // The block's shadow.
        let shade = sum(ground_light(&t, 0.0, 0.0, 16));
        assert!(shade < 0.2 * sum(open), "soft {soft}: {shade} vs {open:?}");
    }
}

// ---- Picture textures --------------------------------------------------------

/// A 2×1 picture, red | blue, kept as an asset.
fn red_blue_asset() -> String {
    crate::io::assets::test_dir();
    let png = crate::io::png::encode_png(2, 1, &[255, 0, 0, 255, 0, 0, 255, 255]);
    crate::io::assets::put(&png, "png").unwrap()
}

fn textured(asset: &str, mapping: crate::scene::Mapping) -> Material {
    Material {
        texture: Some(crate::scene::Texture {
            asset: asset.into(),
            mapping,
            scale: 1.0,
            name: "Red blue".into(),
        }),
        ..matte(GREY)
    }
}

fn near(a: Rgb, b: Rgb) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-3)
}

const PURE_RED: Rgb = [1.0, 0.0, 0.0];
const PURE_BLUE: Rgb = [0.0, 0.0, 1.0];

/// A ray straight down -z at (x, y).
fn down_z(x: f32, y: f32) -> Ray {
    Ray {
        o: Vec3::new(x, y, 6.0),
        d: Vec3::NEG_Z,
    }
}

#[test]
fn texture_replaces_colour() {
    let asset = red_blue_asset();
    let cam = Camera::look_at(Vec3::new(0.0, 0.0, 6.0), Vec3::ZERO, 40.0);
    let mut s = empty(cam.clone());
    add(
        &mut s,
        Shape::Cube,
        place(Vec3::ZERO, 1.0),
        textured(&asset, crate::scene::Mapping::Flat),
    );
    let t = Tracer::new(&s, (32, 32));
    // Flat: u = (x + 1)/2, so the left half is the red pixel's, the right
    // the blue one's.
    assert!(near(t.hit_colour(&down_z(-0.5, 0.2)).unwrap(), PURE_RED));
    assert!(near(t.hit_colour(&down_z(0.5, 0.2)).unwrap(), PURE_BLUE));
    assert!(is_red(t.shade(&down_z(-0.5, 0.2), 0)));
    // Tiled: on a cube twice the size, local x = 0.75 is u = 0.875, a
    // quarter of the way from the blue pixel's centre to the red one's,
    // wrapped round.
    let mut big = empty(cam.clone());
    add(
        &mut big,
        Shape::Cube,
        place(Vec3::ZERO, 2.0),
        textured(&asset, crate::scene::Mapping::Flat),
    );
    let t = Tracer::new(&big, (32, 32));
    let c = t.hit_colour(&down_z(1.5, 0.2)).unwrap();
    assert!(near(c, [0.25, 0.0, 0.75]), "wrapped bilinear {c:?}");
    // Without the texture, the material colour.
    let mut plain = empty(cam);
    add(&mut plain, Shape::Cube, place(Vec3::ZERO, 1.0), matte(GREY));
    let t = Tracer::new(&plain, (32, 32));
    assert!(near(t.hit_colour(&down_z(-0.5, 0.2)).unwrap(), GREY));
}

#[test]
fn texture_follows_object_in_group() {
    let asset = red_blue_asset();
    let mut s = empty(Camera::look_at(Vec3::new(0.0, 0.0, 6.0), Vec3::ZERO, 40.0));
    let g = s.add(
        ObjectKind::Group,
        Transform {
            pos: Vec3::new(10.0, 1.0, -3.0),
            turn: Vec3::new(0.0, 90.0, 0.0),
            size: Vec3::splat(2.0),
        },
        Material::default(),
    );
    let c = add(
        &mut s,
        Shape::Cube,
        place(Vec3::new(0.0, 0.5, 0.0), 1.0),
        textured(&asset, crate::scene::Mapping::Box),
    );
    s.objects.last_mut().unwrap().parent = Some(g);
    let lay = s.layout();
    let world = lay.world[s.objects.iter().position(|o| o.id == c).unwrap()];
    let t = Tracer::new(&s, (32, 32));
    // The front (+z) face, at its own left and right: red and blue
    // wherever the group puts it.
    let n = world.transform_vector3(Vec3::Z).normalize();
    for (x, want) in [(-0.5, PURE_RED), (0.5, PURE_BLUE)] {
        let p = world.transform_point3(Vec3::new(x, 0.2, 1.0));
        let got = t
            .hit_colour(&Ray {
                o: p + n * 5.0,
                d: -n,
            })
            .unwrap();
        assert!(near(got, want), "x {x}: {got:?}");
    }
}

#[test]
fn missing_texture_renders_material_colour_and_notes() {
    crate::io::assets::test_dir();
    let mut with = reference_scene();
    let i = with
        .objects
        .iter()
        .position(|o| matches!(o.kind, ObjectKind::Shape(Shape::Sphere)))
        .unwrap();
    with.objects[i].material.texture = Some(crate::scene::Texture {
        asset: "00000000deadbeef-0.png".into(),
        mapping: crate::scene::Mapping::Sphere,
        scale: 1.0,
        name: "Gone".into(),
    });
    let a = quick(&with, (32, 18), Quality::Draft);
    let b = quick(&reference_scene(), (32, 18), Quality::Draft);
    assert!(a.rgba == b.rgba, "a missing texture renders as none");
    assert!(crate::geom::missing_assets(&with));
    assert!(!crate::geom::missing_assets(&reference_scene()));
    // Opening it says so (R63's note).
    let dir = tempfile::tempdir().unwrap();
    let store = crate::io::store::Store::new(dir.path().to_path_buf());
    let id = store.create();
    store.save(&id, &with, None).unwrap();
    let mut e = crate::editor::Editor::new(crate::io::store::Store::new(dir.path().to_path_buf()));
    e.open_kept(id).unwrap();
    let note = e.note.as_ref().map(|n| n.0.clone()).unwrap_or_default();
    assert!(note.contains(crate::editor::text_edit::MISSING), "{note:?}");
}

#[test]
fn box_mapping_on_a_stretched_cube_in_a_turned_group() {
    let asset = red_blue_asset();
    let mut s = empty(Camera::look_at(Vec3::new(0.0, 0.0, 6.0), Vec3::ZERO, 40.0));
    let g = s.add(
        ObjectKind::Group,
        Transform {
            pos: Vec3::new(-4.0, 2.0, 1.0),
            turn: Vec3::new(25.0, 60.0, -15.0),
            size: Vec3::ONE,
        },
        Material::default(),
    );
    let c = add(
        &mut s,
        Shape::Cube,
        Transform {
            pos: Vec3::ZERO,
            turn: Vec3::new(0.0, 0.0, 10.0),
            size: Vec3::new(1.0, 3.0, 0.5),
        },
        textured(&asset, crate::scene::Mapping::Box),
    );
    s.objects.last_mut().unwrap().parent = Some(g);
    let world = s.layout().world[s.objects.iter().position(|o| o.id == c).unwrap()];
    let normal_m = Mat3::from_mat4(world.inverse()).transpose();
    let t = Tracer::new(&s, (32, 32));
    // (object-space point, face normal, red?): each face in its own plane,
    // left half red and right half blue seen from outside.
    for (p, n, red) in [
        (Vec3::new(-0.5, 0.2, 1.0), Vec3::Z, true),
        (Vec3::new(0.5, 0.2, 1.0), Vec3::Z, false),
        (Vec3::new(1.0, 0.2, 0.5), Vec3::X, true),
        (Vec3::new(1.0, 0.2, -0.5), Vec3::X, false),
        (Vec3::new(-1.0, 0.2, -0.5), Vec3::NEG_X, true),
        (Vec3::new(-0.5, 1.0, 0.3), Vec3::Y, true),
        (Vec3::new(0.5, 1.0, 0.3), Vec3::Y, false),
    ] {
        let at = world.transform_point3(p);
        let wn = (normal_m * n).normalize();
        let got = t
            .hit_colour(&Ray {
                o: at + wn * 5.0,
                d: -wn,
            })
            .unwrap();
        let want = if red { PURE_RED } else { PURE_BLUE };
        assert!(near(got, want), "{p} on {n}: {got:?}");
    }
}

// ---- Layers -------------------------------------------------------------------

fn stripes_layer(drives: crate::scene::Drive, amount: f32) -> crate::scene::material::Layer {
    crate::scene::material::Layer {
        pattern: Pattern::Stripes,
        drives,
        amount,
        scale: 1.0,
        colour: [0.0; 3],
    }
}

#[test]
fn gloss_layer_raises_gloss() {
    use crate::scene::Drive;
    use surface::{Surface, surface_at};
    // Gloss, Mirror and See-through each go toward 1 where the pattern is
    // high, by the layer's amount; the colour and the others stay.
    let mut m = matte(GREY);
    (m.gloss, m.mirror, m.clear) = (0.2, 0.1, 0.3);
    type Get = fn(&Surface) -> f32;
    let props: [(Drive, Get); 3] = [
        (Drive::Gloss, |s| s.gloss),
        (Drive::Mirror, |s| s.mirror),
        (Drive::Clear, |s| s.clear),
    ];
    // Stripes are 1 at x = 0.5 and 0 at x = 1.5.
    let (high, low) = (Vec3::new(0.5, 0.0, 0.0), Vec3::new(1.5, 0.0, 0.0));
    let plain = surface_at(&m, high, Vec3::Z, None);
    for (drive, get) in props {
        let mut l = m.clone();
        l.layers.push(stripes_layer(drive, 0.5));
        let (hi, lo) = (
            surface_at(&l, high, Vec3::Z, None),
            surface_at(&l, low, Vec3::Z, None),
        );
        assert!(
            (get(&hi) - (get(&plain) + 1.0) * 0.5).abs() < 1e-5,
            "{drive:?}"
        );
        assert!((get(&lo) - get(&plain)).abs() < 1e-5, "{drive:?}");
        assert_eq!(hi.colour, plain.colour);
        for (other, g) in props.iter().filter(|(d, _)| *d != drive) {
            assert_eq!(g(&hi), g(&plain), "{drive:?} changed {other:?}");
        }
    }

    // The tracer uses them: a cube's top seen from above, at x = 0.5.
    let mut s = empty(Camera::look_at(Vec3::new(0.0, 6.0, 0.1), Vec3::ZERO, 40.0));
    s.sky.sun_elevation = 60.0;
    let mut base = matte(GREY);
    base.shine = 1.0;
    add(&mut s, Shape::Cube, place(Vec3::ZERO, 1.0), base.clone());
    let ray = Ray {
        o: Vec3::new(0.5, 6.0, 0.2),
        d: Vec3::NEG_Y,
    };
    let shade = |m: &Material| {
        let mut s = s.clone();
        s.objects[0].material = m.clone();
        Tracer::new(&s, (32, 32)).shade(&ray, 0)
    };
    let flat = shade(&base);
    let mut glossy = base.clone();
    glossy.layers.push(stripes_layer(Drive::Gloss, 1.0));
    let lit = shade(&glossy);
    assert!(
        (0..3).all(|i| lit[i] > flat[i] + 1e-3),
        "a highlight: {lit:?} over {flat:?}"
    );
    for drive in [Drive::Mirror, Drive::Clear] {
        let mut l = base.clone();
        l.layers.push(stripes_layer(drive, 1.0));
        assert_ne!(shade(&l), flat, "{drive:?}");
    }
    // Where the stripes are 0 the layer does nothing.
    let off = Ray {
        o: Vec3::new(-0.5, 6.0, 0.2),
        d: Vec3::NEG_Y,
    };
    let at_off = |m: &Material| {
        let mut s = s.clone();
        s.objects[0].material = m.clone();
        Tracer::new(&s, (32, 32)).shade(&off, 0)
    };
    assert_eq!(at_off(&glossy), at_off(&base));
}

// ---- Volumes ---------------------------------------------------------------

/// A medium of `density` per unit and `colour` (black: it only absorbs).
fn fog(density: f32, colour: Rgb, patchiness: f32) -> Material {
    Material {
        name: "Fog".into(),
        volume: Some(crate::scene::Volume {
            density,
            colour,
            patchiness,
        }),
        ..matte([0.9, 0.9, 0.9])
    }
}

#[test]
fn fog_sphere_dims_background_by_beer_lambert() {
    let cam = Vec3::new(0.0, 0.0, 5.0);
    let plain = empty(Camera::look_at(cam, Vec3::ZERO, 40.0));
    let density = 0.7;
    for (shape, inside) in [(Shape::Sphere, false), (Shape::Cube, true)] {
        let mut s = plain.clone();
        add(
            &mut s,
            shape,
            place(Vec3::ZERO, 1.0),
            fog(density, [0.0; 3], 0.0),
        );
        let (bare, with) = (Tracer::new(&plain, (64, 48)), Tracer::new(&s, (64, 48)));
        // Rays from the camera through the solid at a few offsets, and one
        // from inside it (the camera in the fog).
        let mut rays: Vec<(Ray, f32)> = [0.0f32, 0.4, 0.7]
            .into_iter()
            .map(|y| {
                let d = (Vec3::new(0.0, y, 0.0) - cam).normalize();
                let chord = match shape {
                    Shape::Sphere => {
                        // From where it enters to where it leaves.
                        let t0 = ray_sphere(cam, d, Vec3::ZERO, 1.0).unwrap();
                        ray_sphere(cam + d * t0, d, Vec3::ZERO, 1.0).unwrap()
                    }
                    // Into the cube's front face z = 1, out of its back z = -1 or a
                    // side y = ±1, whichever comes first.
                    _ => {
                        let t0 = (1.0 - cam.z) / d.z;
                        let t_back = (-1.0 - cam.z) / d.z;
                        let t_side = if d.y.abs() > 1e-6 {
                            (d.y.signum() - cam.y) / d.y
                        } else {
                            f32::INFINITY
                        };
                        t_back.min(t_side) - t0
                    }
                };
                (Ray { o: cam, d }, chord)
            })
            .collect();
        if inside {
            // From the centre straight out of the +x face: one unit.
            rays.push((
                Ray {
                    o: Vec3::ZERO,
                    d: Vec3::X,
                },
                1.0,
            ));
        }
        for (ray, chord) in rays {
            let (a, b) = (bare.shade(&ray, 0), with.shade(&ray, 0));
            let want = (-density * chord).exp();
            for k in 0..3 {
                let got = b[k] / a[k];
                assert!(
                    (got / want - 1.0).abs() < 0.02,
                    "{shape:?} {ray:?}: {got} vs {want} (chord {chord})"
                );
            }
        }
    }
}

/// A dark card behind the origin, facing +z.
fn dark_backdrop(s: &mut Scene) {
    add(
        s,
        Shape::Square,
        Transform {
            pos: Vec3::new(0.0, 0.0, -3.0),
            turn: Vec3::new(90.0, 0.0, 0.0),
            size: Vec3::new(6.0, 1.0, 6.0),
        },
        matte([0.0; 3]),
    );
}

#[test]
fn lit_smoke_scatters_sun() {
    let cam = Vec3::new(0.0, 0.0, 5.0);
    let mut s = empty(Camera::look_at(cam, Vec3::ZERO, 40.0));
    s.sky.ambient = 0.0;
    // The sun from in front, so the backdrop doesn't shade the smoke.
    s.sky.sun_azimuth = 0.0;
    dark_backdrop(&mut s);
    add(
        &mut s,
        Shape::Sphere,
        place(Vec3::ZERO, 1.0),
        fog(2.0, [0.9, 0.9, 0.9], 0.0),
    );
    let ray = Ray {
        o: cam,
        d: Vec3::NEG_Z,
    };
    let lit = Tracer::new(&s, (64, 48)).shade(&ray, 0);
    let mut dark = s.clone();
    dark.sky.sun_strength = 0.0;
    let unlit = Tracer::new(&dark, (64, 48)).shade(&ray, 0);
    assert!(finite(lit) && finite(unlit));
    assert!(sum(lit) > 0.1, "lit smoke {lit:?}");
    assert!(sum(lit) > 4.0 * sum(unlit) + 0.05, "{lit:?} vs {unlit:?}");
    // Red smoke scatters red.
    s.objects[1].material = fog(2.0, RED, 0.0);
    let red = Tracer::new(&s, (64, 48)).shade(&ray, 0);
    assert!(is_red(red), "{red:?}");
    // Patchy fog lets different light through along equal chords; even fog
    // doesn't. (Parallel rays through a black-fog cube, against the sky.)
    let spread = |patchiness: f32| {
        let mut s = empty(Camera::look_at(cam, Vec3::ZERO, 40.0));
        add(
            &mut s,
            Shape::Cube,
            place(Vec3::ZERO, 1.0),
            fog(1.0, [0.0; 3], patchiness),
        );
        let t = Tracer::new(&s, (64, 48));
        let vals: Vec<f32> = (0..25)
            .map(|i| {
                let o = Vec3::new(
                    -0.8 + 0.4 * (i % 5) as f32,
                    -0.8 + 0.4 * (i / 5) as f32,
                    5.0,
                );
                sum(t.shade(&Ray { o, d: Vec3::NEG_Z }, 0))
            })
            .collect();
        let (lo, hi) = vals
            .iter()
            .fold((f32::INFINITY, 0.0f32), |(a, b), v| (a.min(*v), b.max(*v)));
        (hi - lo) / hi
    };
    let (even, patchy) = (spread(0.0), spread(1.0));
    assert!(even < 1e-4, "even fog varies: {even}");
    assert!(patchy > 0.1, "patchy fog is even: {patchy}");
}

#[test]
fn volume_casts_soft_shadow() {
    let cam_pos = Vec3::new(0.0, 2.0, 6.0);
    let mut s = empty(Camera::look_at(cam_pos, Vec3::ZERO, 45.0));
    add(&mut s, Shape::Ground, Transform::default(), matte(GREY));
    let id = add(
        &mut s,
        Shape::Sphere,
        place(Vec3::new(0.0, 1.0, 0.0), 1.0),
        fog(1.0, [0.9; 3], 0.0),
    );
    let sun = sky::SkyShade::new(&s.sky).sun_dir();
    let on_ground = |p: Vec3| p - sun * (p.y / sun.y);
    let centre = on_ground(Vec3::new(0.0, 1.0, 0.0));
    // The sphere's rim, seen from the sun, lands here: a short chord.
    let side = sun.cross(Vec3::Y).normalize();
    let edge = on_ground(Vec3::new(0.0, 1.0, 0.0) + side * 0.9);
    let lit = centre + side * 3.0;
    let look = |s: &Scene, p: Vec3| {
        let t = Tracer::new(s, (64, 48));
        // Straight down onto the ground, from above the sphere's reach.
        let o = p + Vec3::new(0.0, 0.01, 0.0);
        sum(t.shade(&Ray { o, d: Vec3::NEG_Y }, 0))
    };
    let (c, e, l) = (look(&s, centre), look(&s, edge), look(&s, lit));
    assert!(c < 0.85 * l, "centre {c} vs lit {l}");
    assert!(c < e && e < l, "centre {c}, edge {e}, lit {l}");
    // Lighter than an opaque ball's.
    s.get_mut(id).unwrap().material = matte([0.6; 3]);
    let opaque = look(&s, centre);
    assert!(c > opaque * 1.2, "smoke {c} vs opaque {opaque}");
}

/// Patchy fog in a sphere, a cube and a text, over water, in the reference sky.
fn volume_scene() -> Scene {
    let mut s = reference_scene();
    s.add(
        ObjectKind::Shape(Shape::Sphere),
        place(Vec3::new(0.0, 1.0, 1.5), 0.9),
        fog(1.2, [0.95, 0.9, 0.85], 0.7),
    );
    s.add(
        ObjectKind::Shape(Shape::Cube),
        place(Vec3::new(-0.5, 0.6, -1.0), 0.6),
        fog(3.0, [0.3, 0.5, 0.9], 0.3),
    );
    s.add(
        text("Fog"),
        place(Vec3::new(0.8, 2.4, 0.0), 0.8),
        fog(2.0, [0.9, 0.4, 0.2], 0.5),
    );
    s
}

#[test]
fn volume_deterministic_and_bounded() {
    let s = volume_scene();
    let a = quick(&s, (64, 36), Quality::Good);
    let b = quick(&s, (64, 36), Quality::Good);
    assert!(a.rgba == b.rgba, "two renders differ");
    // The same on one thread.
    let one = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap()
        .install(|| quick(&s, (64, 36), Quality::Good));
    assert!(a.rgba == one.rgba, "one thread differs");
    // A different volume changes the picture: the volumes are traced.
    let plain = quick(&reference_scene(), (64, 36), Quality::Good);
    assert!(a.rgba != plain.rgba);
    let img = image(&s, 64, 36);
    assert!(
        img.iter()
            .all(|c| finite(*c) && c.iter().all(|v| *v < 20.0))
    );
    // At Best too, and from inside a volume.
    let mut inside = s.clone();
    inside.camera = Camera::look_at(Vec3::new(0.0, 1.0, 1.5), Vec3::new(0.0, 1.0, -3.0), 60.0);
    let t = Tracer::new(&inside, (32, 18));
    for y in 0..18 {
        for x in 0..32 {
            let c = t.pixel(x, y, 16);
            assert!(finite(c) && c.iter().all(|v| *v < 20.0), "{x},{y}: {c:?}");
        }
    }
}

#[test]
fn glass_and_fog_mix() {
    // The camera inside a big fog box; in it a glass ball, and a glass
    // ball with fog inside it, over water.
    let mut s = empty(Camera::look_at(
        Vec3::new(0.0, 1.0, 4.0),
        Vec3::new(0.0, 1.0, 0.0),
        50.0,
    ));
    add(
        &mut s,
        Shape::Water,
        Transform::default(),
        preset("Water").unwrap(),
    );
    add(
        &mut s,
        Shape::Cube,
        place(Vec3::new(0.0, 2.0, 0.0), 6.0),
        fog(0.15, [0.9; 3], 0.5),
    );
    add(
        &mut s,
        Shape::Sphere,
        place(Vec3::new(-1.0, 1.0, 0.0), 0.8),
        preset("Glass").unwrap(),
    );
    add(
        &mut s,
        Shape::Sphere,
        place(Vec3::new(1.0, 1.0, 0.0), 0.8),
        preset("Glass").unwrap(),
    );
    add(
        &mut s,
        Shape::Sphere,
        place(Vec3::new(1.0, 1.0, 0.0), 0.6),
        fog(2.0, [0.8, 0.3, 0.3], 0.0),
    );
    let start = Instant::now();
    let img = image(&s, 48, 32);
    let took = start.elapsed();
    assert!(img.iter().all(|c| finite(*c)), "NaN or negative");
    let dimmest = img.iter().map(|c| sum(*c)).fold(f32::INFINITY, f32::min);
    assert!(dimmest > 0.02, "a black hole: {dimmest}");
    assert!(took < Duration::from_secs(5), "took {took:?}");
    // The red fog in the glass ball reddens its middle.
    let mid = |s: &Scene| {
        let o = Vec3::new(0.0, 1.0, 4.0);
        let d = (Vec3::new(1.0, 1.0, 0.0) - o).normalize();
        let c = Tracer::new(s, (48, 32)).shade(&Ray { o, d }, 0);
        c[0] / c[2]
    };
    let mut empty_ball = s.clone();
    empty_ball.objects.pop();
    let (red, clear) = (mid(&s), mid(&empty_ball));
    assert!(
        red > 1.1 * clear,
        "red/blue {red} vs {clear} without the fog"
    );
}

/// The reference scene with a smoke ball (density 1) in front.
fn smoke_scene() -> Scene {
    let mut s = reference_scene();
    s.add(
        ObjectKind::Shape(Shape::Sphere),
        place(Vec3::new(0.0, 1.2, 1.0), 1.0),
        fog(1.0, [0.9; 3], 0.5),
    );
    s
}

#[test]
#[ignore]
fn smoke_scene_speed() {
    let took = timed(&smoke_scene());
    eprintln!("reference + smoke ball, 1920x1080 Good: {took:?}");
    assert!(took <= Duration::from_secs(60), "took {took:?}");
}

/// A thin white fog slab under an overhead sun sends out no more light
/// than it stops (R68). In the tracer's units a white Lambert surface
/// gives back L = E in every direction, π·E per unit area in all; so the
/// slab's ∫ L cos dω over both sides (π × the mean L over cosine-weighted
/// directions) must be ≤ π·E·(1 − e^−τ).
#[test]
fn thin_fog_scatters_no_more_than_it_stops() {
    let mut s = empty(Camera::look_at(Vec3::new(0.0, 5.0, 5.0), Vec3::ZERO, 40.0));
    s.sky.ambient = 0.0;
    s.sky.moon = false;
    s.sky.sun_elevation = 90.0;
    let (density, thick) = (0.2, 0.1);
    add(
        &mut s,
        Shape::Cube,
        Transform {
            pos: Vec3::ZERO,
            size: Vec3::new(50.0, thick / 2.0, 50.0),
            ..Transform::default()
        },
        fog(density, [1.0; 3], 0.0),
    );
    let t = Tracer::new(&s, (64, 48));
    let e = t.sky.sun_light();
    let tau = density * thick;
    let ctx = Ctx::new(0, 0, 0, 1);
    let n = 8;
    let mut out = [0.0f32; 3];
    for side in [Vec3::Y, Vec3::NEG_Y] {
        for i in 0..n * n {
            let (u, v) = sample::square_grid(n, i, (0.5, 0.5));
            let w = sample::cosine_hemisphere(side, u, v);
            let ray = Ray { o: w * 10.0, d: -w };
            let (_, scattered) = t.through_volumes(&ray, f32::INFINITY, 0, ctx);
            for k in 0..3 {
                out[k] += std::f32::consts::PI * scattered[k] / (n * n) as f32;
            }
        }
    }
    for k in 0..3 {
        let stopped = std::f32::consts::PI * e[k] * (1.0 - (-tau).exp());
        assert!(
            out[k] <= stopped,
            "channel {k}: sends {} > stops {stopped}",
            out[k]
        );
        assert!(out[k] > 0.5 * stopped, "channel {k}: sends only {}", out[k]);
    }
}

/// A layer's own space: world x and z, y from its height.
fn layer_at(top: f32, thick: f32) -> Transform {
    Transform {
        pos: Vec3::new(3.0, top, -4.0),
        // Turn and the other sizes are ignored.
        turn: Vec3::new(20.0, 40.0, 10.0),
        size: Vec3::new(7.0, thick, 0.2),
    }
}

#[test]
fn slab_spans_and_glass_depth() {
    use crate::geom::Geom;
    use glam::{Mat4, Quat};
    let g = Geom::Prim(Shape::Slab);
    // Size 1 in a turned group stretched 2 tall: thickness 2, top at 3.
    let m = Mat4::from_scale_rotation_translation(
        Vec3::new(1.0, 2.0, 1.0),
        Quat::from_rotation_z(0.7),
        Vec3::new(5.0, 3.0, -2.0),
    );
    let p = Prepared::new(1, &g, m);
    let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
    let down = Ray {
        o: Vec3::new(0.3, 10.0, 0.4),
        d: Vec3::NEG_Y,
    };
    let s = shapes::spans(&p, &g, &down);
    assert_eq!(s.len(), 1, "{s:?}");
    let exit = s[0].exit.expect("an exit");
    assert!(near(s[0].enter.t, 7.0) && near(exit.t, 9.0), "{s:?}");
    assert_eq!((s[0].enter.n, exit.n), (Vec3::Y, Vec3::NEG_Y));
    // Its own space is the world's, less its height.
    assert!((s[0].enter.local - Vec3::new(0.3, 0.0, 0.4)).length() < 1e-4);
    assert!((exit.local - Vec3::new(0.3, -2.0, 0.4)).length() < 1e-4);
    // Slanted: the same layer, longer.
    let slant = Ray {
        o: Vec3::new(0.0, 10.0, 0.0),
        d: Vec3::new(1.0, -1.0, 0.0).normalize(),
    };
    let s = shapes::spans(&p, &g, &slant);
    let r2 = 2f32.sqrt();
    assert!(near(s[0].enter.t, 7.0 * r2) && near(s[0].exit.unwrap().t, 9.0 * r2));
    // From inside: the exit, with its outward (world) normal.
    for (d, n) in [(Vec3::NEG_Y, Vec3::NEG_Y), (Vec3::Y, Vec3::Y)] {
        let ray = Ray {
            o: Vec3::new(0.0, 2.0, 0.0),
            d,
        };
        let (h, inside) = first_hit(&p, &g, &ray, 1e-4, f32::INFINITY).expect("a face");
        assert!(inside && near(h.t, 1.0) && h.n == n, "{h:?}");
    }
    // Level and outside: nothing.
    let level = Ray {
        o: Vec3::new(0.0, 5.0, 0.0),
        d: Vec3::X,
    };
    assert!(shapes::spans(&p, &g, &level).is_empty());
    // A cloud plane's bottom is at its height; it reaches up.
    let c = Geom::Prim(Shape::CloudPlane);
    let pc = Prepared::new(
        2,
        &c,
        Mat4::from_translation(Vec3::Y * 20.0) * Mat4::from_scale(Vec3::new(1.0, 4.0, 1.0)),
    );
    let from = Ray {
        o: Vec3::new(0.0, 30.0, 0.0),
        d: Vec3::NEG_Y,
    };
    let s = shapes::spans(&pc, &c, &from);
    assert!(
        near(s[0].enter.t, 6.0) && near(s[0].exit.unwrap().t, 10.0),
        "{s:?}"
    );

    // Glass depth: a slanted ray through a glass slab bends steeper and
    // lands short. Without the slab it lands on grey just past a red
    // patch; through 1 unit of glass (bend 1.5) about 0.47 short, on red.
    let mut sc = empty(Camera::look_at(Vec3::new(0.0, 6.0, 6.0), Vec3::ZERO, 40.0));
    add(&mut sc, Shape::Ground, Transform::default(), matte(GREY));
    add(
        &mut sc,
        Shape::Square,
        place(Vec3::new(0.0, 0.01, 0.0), 1.0),
        matte(RED),
    );
    let ray = Ray {
        o: Vec3::new(-1.79, 3.0, 0.0),
        d: Vec3::new(1.0, -1.0, 0.0).normalize(),
    };
    let bare = Tracer::new(&sc, (64, 48)).shade(&ray, 0);
    assert!(!is_red(bare), "{bare:?}");
    let glass = Material {
        clear: 1.0,
        bend: 1.5,
        ..matte([1.0; 3])
    };
    add(&mut sc, Shape::Slab, layer_at(2.0, 1.0), glass);
    let through = Tracer::new(&sc, (64, 48)).shade(&ray, 0);
    assert!(finite(through) && is_red(through), "{through:?}");
}

/// A cloud material: white, density 1.
fn cloud(patchiness: f32) -> Material {
    Material {
        name: "Cloud".into(),
        volume: Some(crate::scene::Volume {
            density: 1.0,
            colour: [1.0; 3],
            patchiness,
        }),
        ..Material::default()
    }
}

fn cloud_scene(patchiness: f32) -> Scene {
    let mut s = empty(Camera::look_at(
        Vec3::new(0.0, 40.0, 10.0),
        Vec3::ZERO,
        40.0,
    ));
    s.sky.sun_elevation = 60.0;
    s.sky.moon = false;
    add(
        &mut s,
        Shape::CloudPlane,
        layer_at(20.0, 4.0),
        cloud(patchiness),
    );
    s
}

#[test]
fn cloud_plane_is_patchy_and_lit() {
    // Straight down through the layer on a grid; what's clouded differs
    // from the clear view by more than a little.
    let rays: Vec<Ray> = (0..400)
        .map(|i| Ray {
            o: Vec3::new(3.1 * (i % 20) as f32, 40.0, 2.9 * (i / 20) as f32),
            d: Vec3::NEG_Y,
        })
        .collect();
    let clear = {
        let mut s = cloud_scene(0.6);
        s.objects.clear();
        let t = Tracer::new(&s, (64, 48));
        rays.iter().map(|r| t.shade(r, 0)).collect::<Vec<_>>()
    };
    let looks = |s: &Scene| {
        let t = Tracer::new(s, (64, 48));
        rays.iter().map(|r| t.shade(r, 0)).collect::<Vec<_>>()
    };
    let clouded = |v: &[Rgb]| -> Vec<bool> {
        v.iter()
            .zip(&clear)
            .map(|(c, k)| (sum(*c) - sum(*k)).abs() > 0.1 * sum(*k))
            .collect()
    };
    let share = |v: &[bool]| v.iter().filter(|c| **c).count() as f32 / v.len() as f32;
    let patchy = looks(&cloud_scene(0.6));
    assert!(patchy.iter().all(|c| finite(*c)));
    let on = clouded(&patchy);
    let p = share(&on);
    assert!(p > 0.15 && p < 0.85, "patchy share {p}");
    // Patchiness 0 is overcast.
    let even = share(&clouded(&looks(&cloud_scene(0.0))));
    assert!(even > 0.9, "overcast share {even}");
    // Lit by the sun: brighter than without it, and whiter (the sun is
    // whiter than the blue ambient light).
    let mut dark = cloud_scene(0.6);
    dark.sky.sun_strength = 0.0;
    let unlit = looks(&dark);
    let blue = |c: Rgb| c[2] / c[0].max(1e-4);
    let (mut lit_sum, mut unlit_sum, mut n) = (0.0, 0.0, 0);
    for i in (0..rays.len()).filter(|i| on[*i]) {
        lit_sum += sum(patchy[i]);
        unlit_sum += sum(unlit[i]);
        n += 1;
        assert!(
            blue(patchy[i]) < blue(unlit[i]),
            "{:?} vs {:?}",
            patchy[i],
            unlit[i]
        );
    }
    assert!(
        n > 0 && lit_sum > 1.3 * unlit_sum,
        "lit {lit_sum} vs {unlit_sum}"
    );
    // From under it, the clouds stand out grey-white on the blue sky.
    let under = |s: &Scene| {
        let t = Tracer::new(s, (64, 48));
        (0..400)
            .map(|i| {
                let o = Vec3::new(3.1 * (i % 20) as f32, 0.0, 2.9 * (i / 20) as f32);
                t.shade(&Ray { o, d: Vec3::Y }, 0)
            })
            .collect::<Vec<_>>()
    };
    let mut sky = cloud_scene(0.6);
    sky.objects.clear();
    let (sky, below) = (under(&sky), under(&cloud_scene(0.6)));
    let greyer = below
        .iter()
        .zip(&sky)
        .filter(|(c, k)| blue(**c) < 0.5 * blue(**k) && c[0] > 2.0 * k[0])
        .count();
    assert!(greyer > 40, "{greyer} of 400 rays see a cloud");
    // Without a volume a cloud plane is nothing at all.
    let mut none = cloud_scene(0.6);
    none.objects[0].material.volume = None;
    assert_eq!(looks(&none), clear);
}

#[test]
fn edge_on_slab_bounded() {
    // A camera inside a fog slab and a cloud layer, looking along them.
    let mut s = empty(Camera::look_at(
        Vec3::new(0.0, 0.5, 0.0),
        Vec3::new(10.0, 0.5, 0.0),
        60.0,
    ));
    add(
        &mut s,
        Shape::Slab,
        layer_at(1.0, 2.0),
        fog(0.3, [0.8; 3], 0.5),
    );
    add(&mut s, Shape::CloudPlane, layer_at(-1.0, 3.0), cloud(0.5));
    let t = Tracer::new(&s, (64, 48));
    let level = Ray {
        o: Vec3::new(0.0, 0.5, 0.0),
        d: Vec3::X,
    };
    for o in &t.objs {
        let sp: Vec<_> = o.volume_spans(&level, 0.0, f32::INFINITY).collect();
        assert_eq!(sp, [(0.0, volume::CAP)]);
        // Nearly level: the far face is past the cap.
        let graze = Ray {
            o: level.o,
            d: Vec3::new(1.0, 1e-5, 0.0).normalize(),
        };
        let sp: Vec<_> = o.volume_spans(&graze, 0.0, f32::INFINITY).collect();
        assert_eq!(sp.len(), 1);
        assert!(sp[0].1 <= volume::CAP, "{sp:?}");
    }
    let start = Instant::now();
    let a = quick(&s, (48, 32), Quality::Good);
    let took = start.elapsed();
    assert!(a.rgba == quick(&s, (48, 32), Quality::Good).rgba);
    assert!(took < Duration::from_secs(20), "took {took:?}");
    let v = t.shade(&level, 0);
    assert!(finite(v) && sum(v) < 20.0, "{v:?}");
    // A glass slab seen edge-on from inside: no NaN, no hang.
    let mut g = empty(s.camera.clone());
    let glass = Material {
        clear: 1.0,
        bend: 1.5,
        ..matte([1.0; 3])
    };
    add(&mut g, Shape::Slab, layer_at(1.0, 2.0), glass);
    let t = Tracer::new(&g, (64, 48));
    for d in [
        Vec3::X,
        Vec3::new(1.0, 1e-4, 0.0),
        Vec3::new(1.0, -1e-3, 0.3),
    ] {
        let c = t.shade(
            &Ray {
                o: level.o,
                d: d.normalize(),
            },
            0,
        );
        assert!(finite(c) && sum(c) < 20.0, "{c:?}");
    }
    let f = quick(&g, (48, 32), Quality::Good);
    assert!(f.done);
}

fn clouds_scene() -> Scene {
    let mut s = reference_scene();
    s.add(
        ObjectKind::Shape(Shape::CloudPlane),
        Transform {
            pos: Vec3::new(0.0, 8.0, 0.0),
            size: Vec3::new(1.0, 4.0, 1.0),
            ..Transform::default()
        },
        cloud(0.6),
    );
    s
}

#[test]
#[ignore]
fn cloud_plane_scene_speed() {
    let took = timed(&clouds_scene());
    eprintln!("reference + cloud plane, 1920x1080 Good: {took:?}");
    assert!(took <= Duration::from_secs(90), "took {took:?}");
}

/// R70: clouds scatter many times, so a sunlit top reads near white and
/// the base stays softly grey.
#[test]
fn cloud_tops_bright_bases_grey() {
    let s = cloud_scene(0.0);
    let t = Tracer::new(&s, (64, 48));
    let mean = |c: Rgb| sum(c) / 3.0;
    let (mut top, mut base) = (0.0, 0.0);
    let n = 100;
    for i in 0..n {
        let (x, z) = (2.3 * (i % 10) as f32, 1.7 * (i / 10) as f32);
        top += mean(t.shade(
            &Ray {
                o: Vec3::new(x, 40.0, z),
                d: Vec3::NEG_Y,
            },
            0,
        ));
        base += mean(t.shade(
            &Ray {
                o: Vec3::new(x, 0.0, z),
                d: Vec3::Y,
            },
            0,
        ));
    }
    let (top, base) = (top / n as f32, base / n as f32);
    assert!(top >= 0.6, "sunlit top {top}");
    assert!(base < top, "base {base} vs top {top}");
    assert!(base > 0.2, "base {base}");
}

/// R72: under a cloud deck the clouds fade out toward the march's cap
/// instead of stopping at it: no hard clear band above the horizon.
#[test]
fn cloud_deck_fades_to_the_horizon() {
    let mut s = empty(Camera::look_at(
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::new(10.0, 1.0, 0.0),
        40.0,
    ));
    add(&mut s, Shape::CloudPlane, layer_at(20.0, 4.0), cloud(0.6));
    let t = Tracer::new(&s, (64, 48));
    // Up through where the deck crosses 1000 units (about 1.09°), in
    // 0.01° steps; higher up, neighbouring rays meet different puffs.
    let col: Vec<f32> = (0..=45)
        .map(|i| {
            let a = (0.8 + 0.01 * i as f32).to_radians();
            let d = Vec3::new(a.cos(), a.sin(), 0.0);
            sum(t.shade(
                &Ray {
                    o: Vec3::new(0.0, 1.0, 0.0),
                    d,
                },
                0,
            ))
        })
        .collect();
    let step = col
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0f32, f32::max);
    // The clear sky there, for scale.
    let clear = col[0];
    // Without the fade the clear band ends in a jump of about half the
    // sky's brightness (1.15 of 2.19); with it, only the far puffs' own
    // patchiness shows (about 0.47).
    assert!(step < 0.3 * clear, "step {step} against sky {clear}");
}

/// Object volumes sit in the sky's haze and fog as surfaces do: a cloud
/// plane about 400 units off fades toward the haze colour, as the deck
/// does, and a cloud inside ground fog toward the fog's. Neither changes
/// what the cloud lets through.
#[test]
fn object_volumes_hazed_and_fogged() {
    let ctx = Ctx::new(0, 0, 0, 4);
    // Low over the ground, up into the layer (20..24) from about 380 on.
    let ray = Ray {
        o: Vec3::new(0.0, 1.0, 0.0),
        d: Vec3::new(400.0, 20.0, 0.0).normalize(),
    };
    let look = |f: &dyn Fn(&mut Scene)| {
        let mut s = cloud_scene(0.0);
        f(&mut s);
        let t = Tracer::new(&s, (64, 48));
        let (through, sc) = t.through_volumes(&ray, f32::INFINITY, 0, ctx);
        (through, sc, t.sky.haze_colour())
    };
    let (through, plain, _) = look(&|_| {});
    assert!(through[0] < 0.5, "the ray meets the cloud: {through:?}");
    assert!(sum(plain) > 0.1, "{plain:?}");
    // Haze: the cloud's light tends to the haze colour times what it stops.
    let (t_h, hazed, hc) = look(&|s| s.sky.haze = 0.5);
    assert_eq!(t_h, through);
    assert!(hazed != plain);
    let off = |c: Rgb| {
        (0..3)
            .map(|k| (c[k] - hc[k] * (1.0 - through[k])).abs())
            .sum::<f32>()
    };
    assert!(
        off(hazed) < 0.5 * off(plain),
        "hazed {hazed:?} vs plain {plain:?} (haze {hc:?})"
    );
    // Fog: a red fog over everything reddens the cloud.
    let (t_f, fogged, _) = look(&|s| {
        s.sky.fog = 0.5;
        s.sky.fog_height = 40.0;
        s.sky.fog_colour = [0.9, 0.1, 0.1];
    });
    assert_eq!(t_f, through);
    let red = |c: Rgb| c[0] / sum(c);
    assert!(
        red(fogged) > red(plain) + 0.1,
        "fogged {fogged:?} vs plain {plain:?}"
    );
}

// ---- Sky 3D clouds ---------------------------------------------------------------

/// An empty scene with the sky's 3D clouds on at `cover`: the sun at 60°,
/// no haze or fog, the deck 60..90 (the defaults).
fn deck_scene(cover: f32) -> Scene {
    let mut s = empty(Camera::look_at(
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::new(10.0, 8.0, 0.0),
        60.0,
    ));
    s.sky.sun_elevation = 60.0;
    s.sky.cloud_cover = cover;
    s.sky.clouds3d = true;
    s
}

/// The ground points under the deck that the cover tests look up from:
/// 30 × 30 of them, 23 units apart (about 17 puffs across).
fn deck_columns() -> impl Iterator<Item = Vec3> {
    (0..900).map(|i| Vec3::new(23.0 * (i % 30) as f32, 0.0, 23.0 * (i / 30) as f32))
}

/// With the switch off, the new numbers change nothing: the reference
/// scene matches its stage 4a fixture byte for byte. On, it doesn't.
#[test]
fn clouds3d_off_identical() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let want = std::fs::read(dir.join("ref64.png")).expect("fixture");
    let (_, _, px) = crate::io::png::decode_png(&want).expect("fixture decodes");
    let mut s = reference_scene();
    s.sky.cloud_thickness = 123.0;
    s.sky.cloud_density = 0.7;
    let f = quick(&s, (64, 36), Quality::Good);
    assert!(
        f.rgba == px,
        "3D cloud numbers changed a render with the switch off"
    );
    assert!(crate::io::png::encode_png(64, 36, &f.rgba) == want);
    s.sky.clouds3d = true;
    assert!(quick(&s, (64, 36), Quality::Good).rgba != px);
}

/// Looking straight up from a grid of ground points, the share of the sky
/// the deck clouds over is within 0.15 of `cloud_cover`, and within 0.1 of
/// the flat layer's share. A column is clouded when the deck stops at
/// least half what a full-thickness cloud would (the flat layer's is when
/// its cloud is more than half on).
#[test]
fn clouds3d_cover_matches_2d_roughly() {
    let cols: Vec<_> = deck_columns().collect();
    let share = |n: usize| n as f32 / cols.len() as f32;
    for cover in [0.2, 0.35, 0.6, 0.8] {
        let s = deck_scene(cover);
        let t = Tracer::new(&s, (64, 48));
        let full = (-s.sky.cloud_density * s.sky.cloud_thickness).exp();
        let deck = share(
            cols.iter()
                .filter(|o| {
                    t.transmit(&Ray { o: **o, d: Vec3::Y }, f32::INFINITY)[0] < (1.0 + full) / 2.0
                })
                .count(),
        );
        // sky.rs's flat layer, 40 units a puff, at the same points.
        let edge = 0.5 + 0.3 * (0.5 - cover);
        let flat = share(
            cols.iter()
                .filter(|o| {
                    let p = Vec3::new(o.x / 40.0, 0.37, o.z / 40.0);
                    0.5 + 0.5 * super::noise::fbm(p, 5) > edge
                })
                .count(),
        );
        assert!(
            (deck - cover).abs() < 0.15 && (deck - flat).abs() < 0.1,
            "cover {cover}: deck {deck}, flat {flat}"
        );
    }
    // No cover, no deck.
    let t = Tracer::new(&deck_scene(0.0), (64, 48));
    assert!(t.deck.is_none());
}

/// The deck is lit from the sun's side: seen from above (the sun at 60°)
/// its tops scatter more light than its bases seen from below, by a lot
/// once it is dense. A camera above the deck sees it too.
#[test]
fn clouds3d_lit_from_sun_side() {
    let ctx = Ctx::new(0, 0, 0, 4);
    let from =
        |t: &Tracer, o: Vec3, d: Vec3| t.through_volumes(&Ray { o, d }, f32::INFINITY, 0, ctx);
    // A thin deck (at most 1.5 deep) is lit nearly evenly; the default
    // (R74) has white tops over grey bases; a dense one more so.
    assert_eq!(Sky::default().cloud_density, 0.15);
    for (density, ratio) in [(0.05, 1.03), (0.15, 1.25), (0.2, 1.3)] {
        let mut s = deck_scene(0.6);
        s.sky.cloud_density = density;
        let t = Tracer::new(&s, (64, 48));
        let full = (-density * s.sky.cloud_thickness).exp();
        let (mut top, mut base, mut n) = (0.0, 0.0, 0);
        for o in deck_columns() {
            if t.transmit(&Ray { o, d: Vec3::Y }, f32::INFINITY)[0] > (1.0 + full) / 2.0 {
                continue;
            }
            let up = from(&t, o, Vec3::Y);
            let down = from(&t, o + Vec3::Y * 200.0, Vec3::NEG_Y);
            assert!(finite(up.1) && finite(down.1));
            assert!(
                down.0[0] < 0.7,
                "from above, the cloud stops light: {:?}",
                down.0
            );
            top += sum(down.1);
            base += sum(up.1);
            n += 1;
        }
        assert!(n > 300, "{n} clouded columns");
        assert!(
            top > ratio * base,
            "density {density}: tops {top} vs bases {base}"
        );
    }
    // The sun lights it: without the sun its tops are far dimmer.
    let (lit, dark) = (deck_scene(0.6), {
        let mut s = deck_scene(0.6);
        s.sky.sun_strength = 0.0;
        s
    });
    let (lt, dt) = (Tracer::new(&lit, (64, 48)), Tracer::new(&dark, (64, 48)));
    let o = deck_columns()
        .find(|o| lt.transmit(&Ray { o: *o, d: Vec3::Y }, f32::INFINITY)[0] < 0.4)
        .unwrap()
        + Vec3::Y * 200.0;
    let (a, b) = (from(&lt, o, Vec3::NEG_Y).1, from(&dt, o, Vec3::NEG_Y).1);
    assert!(sum(a) > 2.0 * sum(b), "{a:?} vs {b:?}");
}

/// The deck replaces the flat layer: a clear column sees exactly the
/// cloudless sky; a clouded one sees cloud. Mirrors see it, sky light is
/// greyed (not darkened to nothing) under it, and it shades the ground.
#[test]
fn clouds3d_in_sky_mirrors_and_light() {
    let s = deck_scene(0.5);
    let t = Tracer::new(&s, (64, 48));
    let mut bare = s.clone();
    (bare.sky.clouds3d, bare.sky.cloud_cover) = (false, 0.0);
    let b = Tracer::new(&bare, (64, 48));
    let up = |o: Vec3| Ray { o, d: Vec3::Y };
    let clear = deck_columns()
        .find(|o| t.transmit(&up(*o), f32::INFINITY) == [1.0; 3])
        .expect("a clear column");
    assert_eq!(t.shade(&up(clear), 0), b.shade(&up(clear), 0));
    let thick = deck_columns()
        .find(|o| t.transmit(&up(*o), f32::INFINITY)[0] < 0.4)
        .expect("a clouded column");
    let (c, k) = (t.shade(&up(thick), 0), b.shade(&up(thick), 0));
    assert!(
        c[0] > 1.5 * k[0] && c[2] / c[0] < 0.8 * k[2] / k[0],
        "{c:?} vs {k:?}"
    );
    // A mirror floor shows the cloud overhead.
    let mut m = deck_scene(0.5);
    let mirror = Material {
        mirror: 1.0,
        ..matte([1.0; 3])
    };
    add(&mut m, Shape::Ground, Transform::default(), mirror);
    let mt = Tracer::new(&m, (64, 48));
    // A ground point whose 45° view up meets thick cloud, seen in the
    // mirror from 1 unit back.
    let rise = Vec3::new(1.0, 1.0, 0.0).normalize();
    let p = deck_columns()
        .find(|o| t.transmit(&Ray { o: *o, d: rise }, f32::INFINITY)[0] < 0.3)
        .expect("a clouded slant");
    let down = Ray {
        o: p + Vec3::new(-1.0, 1.0, 0.0),
        d: Vec3::new(1.0, -1.0, 0.0).normalize(),
    };
    let seen = mt.shade(&down, 0);
    let mut mb = m.clone();
    (mb.sky.clouds3d, mb.sky.cloud_cover) = (false, 0.0);
    let plain = Tracer::new(&mb, (64, 48)).shade(&down, 0);
    assert!(seen[0] > 1.2 * plain[0], "{seen:?} vs {plain:?}");
    // Sky light under an overcast deck: whiter than the blue sky's, and
    // still bright.
    let mut over = deck_scene(1.0);
    over.effects.sky_light = true;
    let mut sky = over.clone();
    sky.sky.clouds3d = false;
    sky.sky.cloud_cover = 0.0;
    let ctx = Ctx::new(3, 5, 0, 16);
    let lo = Tracer::new(&over, (64, 48)).sky_light(Vec3::ZERO, Vec3::Y, 0, ctx);
    let lb = Tracer::new(&sky, (64, 48)).sky_light(Vec3::ZERO, Vec3::Y, 0, ctx);
    assert!(lo[2] / lo[0] < 0.9 * lb[2] / lb[0], "{lo:?} vs {lb:?}");
    assert!(sum(lo) > 0.5 * sum(lb), "{lo:?} vs {lb:?}");
    // Cloud shadows: the sun is dimmer under the thick column.
    let sun = t.sky.sun_dir();
    let shade_at = |o: Vec3| t.transmit(&Ray { o, d: sun }, f32::INFINITY)[0];
    let shaded = deck_columns().filter(|o| shade_at(*o) < 0.5).count();
    assert!(
        shaded > 100,
        "{shaded} of 900 ground points in cloud shadow"
    );
}

/// The reference scene with the sky's 3D clouds on, 1920×1080 Good, in at
/// most 90 s on the M2. `cargo test --release sky3d_reference_speed --
/// --ignored --nocapture`.
#[test]
#[ignore]
fn sky3d_reference_speed() {
    let mut s = reference_scene();
    s.sky.clouds3d = true;
    let took = timed(&s);
    eprintln!("reference + sky 3D clouds, 1920x1080 Good: {took:?}");
    assert!(took <= Duration::from_secs(90), "took {took:?}");
}

// ---- Booleans --------------------------------------------------------------------

const GREEN: Rgb = [0.03, 0.8, 0.03];

/// A group at `at` holding `kids` with their Combine; returns its id.
fn group_of(s: &mut Scene, at: Transform, kids: &[(u64, crate::scene::Combine)]) -> u64 {
    let g = s.add(ObjectKind::Group, at, Material::default());
    for (k, c) in kids {
        let o = s.get_mut(*k).unwrap();
        o.parent = Some(g);
        o.combine = *c;
    }
    g
}

fn down_at(x: f32, z: f32) -> Ray {
    Ray {
        o: Vec3::new(x, 5.0, z),
        d: Vec3::NEG_Y,
    }
}

/// A red cube (−1..1) with a green sphere (radius 0.8 at its top face's
/// centre) cutting it: (scene, cube, sphere).
fn cut_cube() -> (Scene, u64, u64) {
    use crate::scene::Combine::{Cuts, Joins};
    let mut s = empty(Camera::look_at(Vec3::new(0.0, 4.0, 4.0), Vec3::ZERO, 40.0));
    let cube = add(&mut s, Shape::Cube, place(Vec3::ZERO, 1.0), matte(RED));
    let ball = add(
        &mut s,
        Shape::Sphere,
        place(Vec3::new(0.0, 1.0, 0.0), 0.8),
        matte(GREEN),
    );
    group_of(&mut s, Transform::default(), &[(cube, Joins), (ball, Cuts)]);
    (s, cube, ball)
}

#[test]
fn cut_cube_by_sphere_shows_cavity() {
    let (s, cube, ball) = cut_cube();
    let t = Tracer::new(&s, (64, 36));
    // Straight down the middle: into the cavity, onto its floor (the
    // sphere's inside, at y = 0.2), not the sphere's top at 1.8.
    let (id, h, inside) = t.nearest_detail(&down_at(0.0, 0.0)).expect("the cavity");
    assert_eq!(id, ball);
    assert!((h.t - 4.8).abs() < 1e-3, "{}", h.t);
    assert!(!inside, "entering the solid at the cavity floor");
    // The cut face looks out of the solid: up, toward the ray.
    assert!(h.n.y > 0.99, "{:?}", h.n);
    // Beside the cavity, the cube's top.
    let (id, h, _) = t.nearest_detail(&down_at(0.9, 0.9)).expect("the top");
    assert_eq!(id, cube);
    assert!((h.t - 4.0).abs() < 1e-3);
    // Nothing of the sphere stands above the cube.
    let (id, _, _) = t.nearest_detail(&down_at(0.6, 0.0)).expect("the cavity");
    assert_eq!(id, ball);
    let p = down_at(0.6, 0.0).at(t.nearest_hit(&down_at(0.6, 0.0)).unwrap().1);
    assert!(p.y < 1.0, "{p:?}");
    // Light gets out of the cavity through its mouth (shadows use the
    // same solid); out of the cube's side it doesn't.
    let up = Ray {
        o: Vec3::new(0.0, 0.5, 0.0),
        d: Vec3::Y,
    };
    assert_eq!(t.transmit(&up, f32::INFINITY), [1.0; 3]);
    let side = Ray {
        o: Vec3::new(0.0, 0.5, 0.0),
        d: Vec3::X,
    };
    assert_eq!(t.transmit(&side, f32::INFINITY), [0.0; 3]);
    // A picture of it is finite and shows both colours.
    let img = image(&s, 64, 36);
    assert!(img.iter().all(|c| finite(*c)));
    assert!(img.iter().any(|c| is_red(*c)));
    assert!(img.iter().any(|c| c[1] > 2.0 * c[0] && c[1] > 2.0 * c[2]));
}

#[test]
fn cut_surface_takes_cutter_material() {
    let (s, _, _) = cut_cube();
    let t = Tracer::new(&s, (64, 36));
    let floor = t.hit_colour(&down_at(0.0, 0.0)).unwrap();
    assert_eq!(floor, GREEN);
    let top = t.hit_colour(&down_at(0.9, 0.9)).unwrap();
    assert_eq!(top, RED);
    // A group of cuts alone shows nothing.
    let mut only = s.clone();
    for o in &mut only.objects {
        if o.parent.is_some() {
            o.combine = crate::scene::Combine::Cuts;
        }
    }
    let t = Tracer::new(&only, (64, 36));
    assert!(t.nearest_hit(&down_at(0.0, 0.0)).is_none());
    assert!(t.nearest_hit(&down_at(0.9, 0.9)).is_none());
}

#[test]
fn overlap_sphere_cube_is_lens() {
    use crate::scene::Combine::KeepsOverlap;
    let mut s = empty(Camera::look_at(Vec3::new(0.0, 0.0, 6.0), Vec3::ZERO, 40.0));
    let ball = add(&mut s, Shape::Sphere, place(Vec3::ZERO, 1.0), matte(RED));
    let cube = add(
        &mut s,
        Shape::Cube,
        place(Vec3::new(1.0, 0.0, 0.0), 1.0),
        matte(GREEN),
    );
    group_of(
        &mut s,
        Transform::default(),
        &[(ball, KeepsOverlap), (cube, KeepsOverlap)],
    );
    let t = Tracer::new(&s, (64, 36));
    let toward = |x: f32| Ray {
        o: Vec3::new(x, 0.0, 6.0),
        d: Vec3::NEG_Z,
    };
    // In both: the sphere's face.
    let (id, h, _) = t.nearest_detail(&toward(0.5)).expect("the overlap");
    assert_eq!(id, ball);
    assert!((h.t - (6.0 - 0.75f32.sqrt())).abs() < 1e-3, "{}", h.t);
    // In one only: nothing.
    assert!(t.nearest_hit(&toward(-0.5)).is_none());
    assert!(t.nearest_hit(&toward(1.5)).is_none());
    // From −x: the cube's face at x = 0 bounds it.
    let along = Ray {
        o: Vec3::new(-5.0, 0.0, 0.0),
        d: Vec3::X,
    };
    let (id, h, _) = t.nearest_detail(&along).expect("the flat side");
    assert_eq!(id, cube);
    assert!((h.t - 5.0).abs() < 1e-3);
    assert!(h.n.x < -0.99);
}

#[test]
fn joins_union() {
    use crate::scene::Combine::{Joins, Normal};
    let mut s = empty(Camera::look_at(Vec3::new(0.0, 0.0, 6.0), Vec3::ZERO, 40.0));
    let a = add(&mut s, Shape::Sphere, place(Vec3::ZERO, 1.0), matte(RED));
    let b = add(
        &mut s,
        Shape::Sphere,
        place(Vec3::new(1.0, 0.0, 0.0), 1.0),
        matte(GREEN),
    );
    let c = add(
        &mut s,
        Shape::Cube,
        place(Vec3::new(0.0, 0.0, 0.5), 0.2),
        matte(GREY),
    );
    group_of(
        &mut s,
        Transform::default(),
        &[(a, Joins), (b, Joins), (c, Normal)],
    );
    let t = Tracer::new(&s, (64, 36));
    // From a's centre toward b: a's own surface inside b is gone; the ray
    // leaves through b's far side.
    let out = Ray {
        o: Vec3::ZERO,
        d: Vec3::X,
    };
    let (id, h, inside) = t.nearest_detail(&out).expect("b's far side");
    assert_eq!(id, b);
    assert!((h.t - 2.0).abs() < 1e-3, "{}", h.t);
    assert!(inside);
    // From outside along x: a's near side.
    let along = Ray {
        o: Vec3::new(-5.0, 0.0, 0.0),
        d: Vec3::X,
    };
    let (id, h, _) = t.nearest_detail(&along).unwrap();
    assert_eq!((id, (h.t - 4.0).abs() < 1e-3), (a, true));
    // A Normal member is itself, inside the union or not.
    let (id, _, _) = t
        .nearest_detail(&Ray {
            o: Vec3::new(0.0, 0.0, 0.0),
            d: Vec3::Z,
        })
        .unwrap();
    assert_eq!(id, c);
    // A sub-group with booleans takes part as one solid: here it cuts.
    use crate::scene::Combine::Cuts;
    let mut n = s.clone();
    n.get_mut(c).unwrap().combine = Normal;
    let d = add(
        &mut n,
        Shape::Sphere,
        place(Vec3::new(1.0, 0.0, 0.0), 0.5),
        matte(GREY),
    );
    let e = add(
        &mut n,
        Shape::Cube,
        place(Vec3::new(1.0, 0.0, 0.0), 0.3),
        matte(GREY),
    );
    let inner = group_of(&mut n, Transform::default(), &[(d, Joins), (e, Cuts)]);
    let outer = n
        .objects
        .iter()
        .find(|o| o.kind == ObjectKind::Group)
        .unwrap()
        .id;
    let g = n.get_mut(inner).unwrap();
    g.parent = Some(outer);
    g.combine = Cuts;
    let t = Tracer::new(&n, (64, 36));
    // Down x = 1.4 through b: the sub-solid (d less e) cuts a shell from
    // 0.3 out to 0.5 round b's centre.
    let ray = Ray {
        o: Vec3::new(1.4, 0.0, 5.0),
        d: Vec3::NEG_Z,
    };
    let (id, h, _) = t.nearest_detail(&ray).unwrap();
    assert_eq!(id, b);
    assert!((h.t - (5.0 - 0.84f32.sqrt())).abs() < 1e-3, "{}", h.t);
    // Down x = 1.0: b, then the shell's cut; past it the cube e (not a
    // cutter of b any more, since e is cut from d) leaves b whole there.
    let ray = Ray {
        o: Vec3::new(1.0, 0.0, 5.0),
        d: Vec3::NEG_Z,
    };
    let spans_hit = t.nearest_detail(&ray).unwrap();
    assert_eq!(spans_hit.0, b);
    assert!((spans_hit.1.t - 4.0).abs() < 1e-3);
    let inside = Ray {
        o: Vec3::new(1.0, 0.0, 0.7),
        d: Vec3::NEG_Z,
    };
    // From inside b (above the shell), the shell's outer face (d's,
    // turned round: out of the solid, into the shell) is next, at z = 0.5.
    let (id, h, inside_b) = t.nearest_detail(&inside).unwrap();
    assert_eq!(id, d);
    assert!((h.t - 0.2).abs() < 1e-3, "{}", h.t);
    assert!(inside_b);
    assert!(h.n.z < -0.99, "{:?}", h.n);
}

/// A slot cut clean through a cube, its faces on the cube's (top, front
/// and back), the whole group turned and moved so nothing lines up
/// exactly: the slot shows its floor, with at most a thin seam, and the
/// picture has no NaN, opaque or glass.
#[test]
fn csg_coincident_and_glass() {
    use crate::scene::Combine::{Cuts, Joins};
    let build = |base: Material| {
        let mut s = empty(Camera::look_at(
            Vec3::new(0.3, 4.0, 3.5),
            Vec3::new(0.3, 0.6, 0.0),
            40.0,
        ));
        let cube = add(&mut s, Shape::Cube, place(Vec3::ZERO, 0.7), base);
        let slot = s.add(
            ObjectKind::Shape(Shape::Cube),
            // Turned a quarter, so its faces' sums round differently.
            Transform {
                pos: Vec3::new(0.0, 0.35, 0.0),
                turn: Vec3::new(0.0, 90.0, 0.0),
                size: Vec3::new(0.7, 0.35, 0.35),
            },
            matte(GREEN),
        );
        let at = Transform {
            pos: Vec3::new(0.3, 0.6, -0.1),
            turn: Vec3::new(13.0, 33.0, 7.0),
            size: Vec3::splat(1.0),
        };
        let g = group_of(&mut s, at, &[(cube, Joins), (slot, Cuts)]);
        (s, g, cube, slot)
    };
    let (s, g, cube, slot) = build(matte(RED));
    let t = Tracer::new(&s, (64, 36));
    let world = s.world_matrix(g);
    let along = |v: Vec3| world.transform_vector3(v).normalize();
    // Down into the slot over a grid: its floor (the cutter's), never the
    // cube's top.
    let (mut seam, mut n) = (0, 0);
    for i in 0..30 {
        for j in 0..60 {
            let x = -0.34 + 0.68 * i as f32 / 29.0;
            let z = -0.69 + 1.38 * j as f32 / 59.0;
            let o = world.transform_point3(Vec3::new(x, 3.0, z));
            let ray = Ray {
                o,
                d: along(Vec3::NEG_Y),
            };
            n += 1;
            match t.nearest_detail(&ray) {
                Some((id, h, _)) if id == slot && (h.t - 3.0).abs() < 1e-3 => {}
                Some((id, _, _)) => {
                    assert!(id == cube || id == slot);
                    seam += 1;
                }
                None => seam += 1,
            }
        }
    }
    assert!(seam * 100 <= n, "{seam} of {n} rays missed the slot floor");
    // Along the slot (in through its open end, on the front face): clear
    // through, nothing in the way.
    let (mut blocked, mut m) = (0, 0);
    for i in 1..10 {
        for j in 1..10 {
            let local = Vec3::new(-0.35 + 0.07 * i as f32, 0.07 * j as f32, 4.0);
            let o = world.transform_point3(local);
            m += 1;
            if t.nearest_hit(&Ray {
                o,
                d: along(Vec3::NEG_Z),
            })
            .is_some()
            {
                blocked += 1;
            }
        }
    }
    assert!(
        blocked * 100 <= m,
        "{blocked} of {m} rays met a face in the slot"
    );
    // No NaN, opaque or glass.
    for base in [matte(RED), preset("Glass").unwrap()] {
        let (s, ..) = build(base);
        let f = quick(&s, (64, 36), Quality::Good);
        let img = image(&s, 64, 36);
        assert!(img.iter().all(|c| finite(*c)), "a NaN or negative");
        let green = |p: &[u8]| u16::from(p[1]) > 2 * u16::from(p[0].max(1));
        assert!(f.rgba.chunks(4).any(green));
    }
}

/// A fog cube cut by a sphere: the fog fills the cube less the sphere.
#[test]
fn csg_volume_fills_the_solid() {
    let (mut s, cube, _) = cut_cube();
    s.get_mut(cube).unwrap().material.volume = Some(crate::scene::Volume {
        density: 3.0,
        colour: [1.0; 3],
        patchiness: 0.0,
    });
    let t = Tracer::new(&s, (64, 36));
    // No surface at all: the fog has none, and the cut face is the fog's.
    assert!(t.nearest_hit(&down_at(0.0, 0.0)).is_none());
    // Down the middle the fog runs from the cavity's floor (y = 0.2) to
    // the cube's bottom: 1.2 deep. Beside the cavity, 2.
    let mid = t.transmit(&down_at(0.0, 0.0), f32::INFINITY)[0];
    let edge = t.transmit(&down_at(0.9, 0.9), f32::INFINITY)[0];
    assert!((mid - (-3.0f32 * 1.2).exp()).abs() < 0.01, "{mid}");
    assert!((edge - (-3.0f32 * 2.0).exp()).abs() < 0.01, "{edge}");
    // Seen, it is there: white fog in front of the sky.
    let fog = t.shade(&down_at(0.9, 0.9), 0);
    let mut bare = s.clone();
    bare.objects.retain(|o| o.parent.is_none());
    let sky = Tracer::new(&bare, (64, 36)).shade(&down_at(0.9, 0.9), 0);
    assert!(fog != sky, "{fog:?} vs {sky:?}");
}

/// The reference scene plus a cube cut by 3 spheres and a sphere–cube
/// overlap, 1920×1080 Good, in at most 30 s. `cargo test --release
/// csg_reference_speed -- --ignored --nocapture`.
#[test]
#[ignore]
fn csg_reference_speed() {
    use crate::scene::Combine::{Cuts, Joins, KeepsOverlap};
    let mut s = reference_scene();
    let p = |n: &str| preset(n).unwrap();
    let cube = add(
        &mut s,
        Shape::Cube,
        place(Vec3::new(0.0, 0.8, 0.5), 0.7),
        p("Marble"),
    );
    let mut kids = vec![(cube, Joins)];
    for (x, y, z) in [(0.7, 1.5, 0.5), (-0.7, 0.8, 1.2), (0.0, 0.1, 1.2)] {
        let b = add(
            &mut s,
            Shape::Sphere,
            place(Vec3::new(x, y, z), 0.5),
            p("Gold"),
        );
        kids.push((b, Cuts));
    }
    group_of(&mut s, Transform::default(), &kids);
    let ball = add(
        &mut s,
        Shape::Sphere,
        place(Vec3::new(-0.6, 2.4, -0.8), 0.7),
        p("Glass"),
    );
    let box_ = add(
        &mut s,
        Shape::Cube,
        place(Vec3::new(-0.1, 2.4, -0.8), 0.6),
        p("Glass"),
    );
    group_of(
        &mut s,
        Transform::default(),
        &[(ball, KeepsOverlap), (box_, KeepsOverlap)],
    );
    let took = timed(&s);
    eprintln!("reference + booleans, 1920x1080 Good: {took:?}");
    assert!(took <= Duration::from_secs(30), "took {took:?}");
}

/// A cutter flush against a glass cube from outside (its face on the
/// cube's +x face) takes nothing away: rays in and out there meet the
/// glass itself, so it refracts in and out of the same material.
#[test]
fn flush_cutter_leaves_base_face() {
    use crate::scene::Combine::{Cuts, Joins};
    let mut s = empty(Camera::look_at(Vec3::new(6.0, 1.0, 3.0), Vec3::ZERO, 40.0));
    let glass = preset("Glass").unwrap();
    let cube = add(&mut s, Shape::Cube, place(Vec3::ZERO, 1.0), glass.clone());
    let cutter = add(
        &mut s,
        Shape::Cube,
        place(Vec3::new(2.0, 0.0, 0.0), 1.0),
        matte(GREEN),
    );
    let at = Transform {
        pos: Vec3::new(0.2, 0.7, -0.3),
        turn: Vec3::new(10.0, 25.0, 5.0),
        size: Vec3::ONE,
    };
    let g = group_of(&mut s, at, &[(cube, Joins), (cutter, Cuts)]);
    let t = Tracer::new(&s, (64, 36));
    let w = s.world_matrix(g);
    let dir = |v: Vec3| w.transform_vector3(v).normalize();
    for (y, z) in [(0.3, 0.2), (-0.6, 0.7), (0.0, 0.0), (0.9, -0.9)] {
        // In through the flush face, from beyond the cutter.
        let ray = Ray {
            o: w.transform_point3(Vec3::new(5.0, y, z)),
            d: dir(Vec3::NEG_X),
        };
        let (id, h, inside) = t.nearest_detail(&ray).expect("the glass");
        assert_eq!((id, inside), (cube, false), "{y} {z}");
        assert!((h.t - 4.0).abs() < 1e-3);
        assert!(h.n.dot(dir(Vec3::X)) > 0.999, "{:?}", h.n);
        assert_eq!(
            t.hit_colour(&ray).unwrap(),
            t.hit_colour(&Ray {
                o: w.transform_point3(Vec3::new(y, 5.0, z)),
                d: dir(Vec3::NEG_Y),
            })
            .unwrap()
        );
        // And out through it, from inside.
        let out = Ray {
            o: w.transform_point3(Vec3::new(0.0, y, z)),
            d: dir(Vec3::X),
        };
        let (id, h, inside) = t.nearest_detail(&out).expect("the glass");
        assert_eq!((id, inside), (cube, true), "{y} {z}");
        assert!((h.t - 1.0).abs() < 1e-3);
    }
    let img = image(&s, 64, 36);
    assert!(img.iter().all(|c| finite(*c)));
}

/// A slab floor with a sphere cutting a pond in it (R82): the pond shows,
/// and the slab's faces face up and down whatever the group's turn.
#[test]
fn slab_pond_cut_by_sphere() {
    use crate::scene::Combine::{Cuts, Joins};
    let mut s = empty(Camera::look_at(Vec3::new(0.0, 4.0, 6.0), Vec3::ZERO, 40.0));
    let slab = s.add(
        ObjectKind::Shape(Shape::Slab),
        Transform {
            size: Vec3::new(1.0, 2.0, 1.0),
            ..Transform::default()
        },
        matte(RED),
    );
    let pond = add(&mut s, Shape::Sphere, place(Vec3::ZERO, 1.2), matte(GREEN));
    let at = Transform {
        turn: Vec3::new(0.0, 0.0, 30.0),
        ..Transform::default()
    };
    group_of(&mut s, at, &[(slab, Joins), (pond, Cuts)]);
    let t = Tracer::new(&s, (64, 36));
    // In the pond: its floor, the sphere's inside, 1.2 down; facing up.
    let (id, h, _) = t.nearest_detail(&down_at(0.0, 0.0)).expect("the pond");
    assert_eq!(id, pond);
    assert!((h.t - 6.2).abs() < 1e-3, "{}", h.t);
    assert!(h.n.y > 0.999, "{:?}", h.n);
    // Beside it, the slab's top, facing straight up.
    let (id, h, _) = t.nearest_detail(&down_at(3.0, 0.5)).expect("the slab");
    assert_eq!(id, slab);
    assert!((h.t - 5.0).abs() < 1e-3, "{}", h.t);
    assert_eq!(h.n, Vec3::Y);
    // From below, its bottom (2 thick), facing straight down.
    let up = Ray {
        o: Vec3::new(3.0, -6.0, 0.5),
        d: Vec3::Y,
    };
    let (id, h, _) = t.nearest_detail(&up).expect("the slab's bottom");
    assert_eq!(id, slab);
    assert!((h.t - 4.0).abs() < 1e-3, "{}", h.t);
    assert_eq!(h.n, Vec3::NEG_Y);
    // Under the pond the slab is cut through (the sphere reaches 1.2
    // down, the slab 2): from below, the bottom is there.
    let (id, _, _) = t
        .nearest_detail(&Ray {
            o: Vec3::new(0.0, -6.0, 0.0),
            d: Vec3::Y,
        })
        .unwrap();
    assert_eq!(id, slab);
    let img = image(&s, 64, 36);
    assert!(img.iter().all(|c| finite(*c)));
    assert!(img.iter().any(|c| is_red(*c)));
    assert!(img.iter().any(|c| c[1] > 2.0 * c[0] && c[1] > 2.0 * c[2]));
}

// ---- Blobs ---------------------------------------------------------------------

fn blob(s: &mut Scene, strength: f32, at: Transform, m: Material) -> u64 {
    s.add(ObjectKind::Shape(Shape::Blob { strength }), at, m)
}

/// Straight down at (x, 0) from y = 5.
fn down(x: f32) -> Ray {
    down_at(x, 0.0)
}

/// Two unit blobs 1.6 apart (x = ±0.8, alone each a ball of radius √½)
/// fuse: their field between them is 0.259, over the surface's 0.25. In
/// different groups they don't, nor 2.6 apart.
#[test]
fn two_blobs_fuse_when_close_split_when_far() {
    let scene = |gap: f32, apart: bool| {
        let mut s = empty(Camera::look_at(Vec3::new(0.0, 0.0, 8.0), Vec3::ZERO, 40.0));
        let a = blob(
            &mut s,
            1.0,
            place(Vec3::new(-gap / 2.0, 0.0, 0.0), 1.0),
            matte(RED),
        );
        let b = blob(
            &mut s,
            1.0,
            place(Vec3::new(gap / 2.0, 0.0, 0.0), 1.0),
            matte(GREEN),
        );
        if apart {
            group_of(
                &mut s,
                Transform::default(),
                &[(a, crate::scene::Combine::Normal)],
            );
        }
        (s, a, b)
    };
    let (s, a, _) = scene(1.6, false);
    let t = Tracer::new(&s, (64, 36));
    // Down through the middle: the bridge.
    let (id, h, inside) = t.nearest_detail(&down(0.0)).expect("fused: a bridge");
    assert!(id == a && !inside, "the set is the first blob's");
    assert!(h.t > 4.9 && h.t < 5.0, "{}", h.t);
    assert!(h.n.distance(Vec3::Y) < 1e-3, "{}", h.n);
    // The first blob's material, all over.
    assert!(is_red(t.hit_colour(&down(0.7)).unwrap()));
    // Along x: one stretch through both.
    let along = Ray {
        o: Vec3::new(-5.0, 0.0, 0.0),
        d: Vec3::X,
    };
    let enter = t.nearest_hit(&along).unwrap().1;
    let inner = Ray {
        o: along.at(enter + 0.01),
        d: Vec3::X,
    };
    let (_, out, inside) = t.nearest_detail(&inner).unwrap();
    assert!(inside);
    assert!((enter + 0.01 + out.t - (5.0 + 0.8 + 0.5f32.sqrt())).abs() < 1e-3);
    // Each in its own group: no bridge, two balls.
    let (s, ..) = scene(1.6, true);
    let t = Tracer::new(&s, (64, 36));
    assert!(t.nearest_hit(&down(0.0)).is_none(), "not fused");
    assert!(t.nearest_hit(&down(-0.8)).is_some() && t.nearest_hit(&down(0.8)).is_some());
    let (_, h, _) = t.nearest_detail(&down(0.8)).unwrap();
    assert!(
        (h.t - (5.0 - 0.5f32.sqrt())).abs() < 1e-4,
        "a ball alone: {}",
        h.t
    );
    // Far apart: two balls.
    let (s, ..) = scene(2.6, false);
    let t = Tracer::new(&s, (64, 36));
    assert!(t.nearest_hit(&down(0.0)).is_none(), "too far to fuse");
    let enter = t.nearest_hit(&along).unwrap().1;
    let (_, out, inside) = t
        .nearest_detail(&Ray {
            o: along.at(enter + 0.01),
            d: Vec3::X,
        })
        .unwrap();
    assert!(
        inside && out.t < 1.5,
        "the first ball's far side: {}",
        out.t
    );
}

/// Some blobs fused, turned and sized, in a turned and sized group; and
/// two top-level ones, one behind the camera.
fn blob_cluster() -> (Scene, u64) {
    let mut s = empty(Camera::look_at(
        Vec3::new(2.0, 2.5, 6.0),
        Vec3::new(0.0, 0.8, 0.0),
        38.0,
    ));
    let at = |pos: Vec3, turn: Vec3, size: Vec3| Transform { pos, turn, size };
    let mut kids = Vec::new();
    for (pos, turn, size, s_) in [
        (Vec3::ZERO, Vec3::ZERO, Vec3::splat(1.0), 1.0),
        (
            Vec3::new(1.1, 0.3, 0.2),
            Vec3::new(0.0, 30.0, 20.0),
            Vec3::new(1.2, 0.6, 0.8),
            1.6,
        ),
        (
            Vec3::new(-0.6, 0.9, 0.4),
            Vec3::new(40.0, 0.0, 0.0),
            Vec3::splat(0.7),
            0.7,
        ),
        (
            Vec3::new(0.2, -0.2, -1.1),
            Vec3::new(0.0, 60.0, 0.0),
            Vec3::new(0.5, 1.4, 0.5),
            2.0,
        ),
        (Vec3::new(0.5, 1.4, -0.4), Vec3::ZERO, Vec3::splat(0.5), 0.4),
    ] {
        kids.push((
            blob(&mut s, s_, at(pos, turn, size), matte(RED)),
            crate::scene::Combine::Normal,
        ));
    }
    let g = group_of(
        &mut s,
        at(
            Vec3::new(0.0, 0.9, 0.0),
            Vec3::new(10.0, -25.0, 5.0),
            Vec3::new(1.1, 0.9, 1.0),
        ),
        &kids,
    );
    blob(
        &mut s,
        1.2,
        place(Vec3::new(-2.2, 0.5, 1.0), 0.8),
        matte(GREY),
    );
    // Behind the camera: never seen.
    blob(
        &mut s,
        1.0,
        place(Vec3::new(2.4, 2.9, 7.5), 1.0),
        matte(GREY),
    );
    (s, g)
}

/// 64 blobs packed 4×4×4, jittered, in a turned group: one fused set,
/// every ray through many of them.
fn packed_64() -> Scene {
    let mut s = empty(Camera::look_at(
        Vec3::new(3.0, 3.5, 5.5),
        Vec3::new(0.0, 1.2, 0.0),
        40.0,
    ));
    let mut kids = Vec::new();
    for k in 0..64u32 {
        let (i, j, l) = (k % 4, (k / 4) % 4, k / 16);
        let r = |n: u32| (hash(k * 7 + n) >> 8) as f32 / (1u32 << 24) as f32 - 0.5;
        let pos = Vec3::new(i as f32, j as f32, l as f32) * 0.55 - Vec3::splat(0.825)
            + Vec3::new(r(1), r(2), r(3)) * 0.2;
        let at = Transform {
            pos,
            turn: Vec3::new(r(4), r(5), r(6)) * 90.0,
            size: Vec3::new(0.55 + r(7) * 0.2, 0.5 + r(8) * 0.2, 0.6 + r(9) * 0.2),
        };
        let b = blob(&mut s, 0.7 + r(10) * 0.6, at, matte(RED));
        kids.push((b, crate::scene::Combine::Normal));
    }
    group_of(
        &mut s,
        Transform {
            pos: Vec3::new(0.0, 1.2, 0.0),
            turn: Vec3::new(15.0, 30.0, -10.0),
            size: Vec3::ONE,
        },
        &kids,
    );
    s
}

/// Pixels of a `w`×`h` view where the traced blobs and their sets'
/// marching-cubes meshes disagree, and how many the tracer covers.
fn mesh_mask_differs(s: &Scene, w: u32, h: u32) -> (usize, usize) {
    let t = Tracer::new(s, (w, h));
    let lay = s.layout();
    let meshes: Vec<(Prepared, crate::geom::Geom)> = blob::sets(s, &lay, |i| lay.shown[i])
        .into_iter()
        .map(|set| {
            let g = crate::geom::Geom::Mesh(crate::geom::blob_mesh_of(&set.blobs));
            (Prepared::new(1, &g, set.world), g)
        })
        .collect();
    let (mut differ, mut shown) = (0, 0);
    for y in 0..h {
        for x in 0..w {
            let ray = t.camera_ray(x as f32 + 0.5, y as f32 + 0.5);
            let traced = t.nearest_hit(&ray).is_some();
            let meshed = meshes
                .iter()
                .any(|(p, g)| first_hit(p, g, &ray, 1e-4, f32::INFINITY).is_some());
            shown += usize::from(traced);
            differ += usize::from(traced != meshed);
        }
    }
    (differ, shown)
}

/// R84: 64 overlapping blobs fuse into one set, and its surface has no
/// holes: the 256-step cap is per stretch, so long rays through many
/// blobs don't run out.
#[test]
fn sixty_four_fused_blobs_no_holes() {
    let s = packed_64();
    let lay = s.layout();
    let sets = blob::sets(&s, &lay, |i| lay.shown[i]);
    assert_eq!(sets.len(), 1);
    assert_eq!(sets[0].blobs.len(), 64);
    let (differ, shown) = mesh_mask_differs(&s, 64, 64);
    eprintln!("64 packed: {differ} of 4096 differ, {shown} shown");
    assert!(shown > 600, "the blobs fill the view: {shown}");
    assert!(differ * 100 <= 64 * 64, "{differ} pixels differ");
    assert!(image(&s, 32, 32).iter().all(|c| finite(*c)));
}

/// The traced surface matches the marching-cubes mesh pixel for pixel
/// (to the grid's error, ≤ 1%), grazing edges and all: the step bound
/// misses nothing.
#[test]
fn blob_surface_has_no_holes() {
    let (s, _) = blob_cluster();
    let lay = s.layout();
    let sets = blob::sets(&s, &lay, |i| lay.shown[i]);
    assert_eq!(sets.len(), 2, "the group's set, and the top-level one");
    let (differ, shown) = mesh_mask_differs(&s, 64, 64);
    eprintln!("cluster: {differ} of 4096 differ, {shown} shown");
    assert!(shown > 600, "the blobs fill the view: {shown}");
    assert!(differ * 100 <= 64 * 64, "{differ} pixels differ");
    let img = image(&s, 48, 48);
    assert!(img.iter().all(|c| finite(*c)));
}

/// A glass set is closed: a ray that goes in comes out, from wherever
/// inside; a glass render has no NaN.
#[test]
fn blob_glass_closed() {
    let (mut s, g) = blob_cluster();
    for o in &mut s.objects {
        if o.parent == Some(g) {
            o.material = preset("Glass").unwrap();
        }
    }
    let t = Tracer::new(&s, (64, 36));
    let (mut tried, mut open) = (0, 0);
    for y in 0..36 {
        for x in 0..64 {
            let ray = t.camera_ray(x as f32 + 0.5, y as f32 + 0.5);
            let Some((_, h, inside)) = t.nearest_detail(&ray) else {
                continue;
            };
            assert!(!inside, "the camera is outside");
            if h.n.dot(ray.d) > -0.2 {
                continue;
            }
            // Just inside, on along the ray and bent as glass bends it.
            let p = ray.at(h.t) - h.n * 2e-3;
            let bent = (ray.d - h.n * 0.4).normalize();
            for d in [ray.d, bent] {
                tried += 1;
                match t.nearest_detail(&Ray { o: p, d }) {
                    Some((_, out, true)) if out.t > 0.0 && out.n.dot(d) > 0.0 => {}
                    _ => open += 1,
                }
            }
        }
    }
    assert!(tried > 400, "{tried}");
    assert_eq!(open, 0, "{open} of {tried} rays inside found no way out");
    for q in [Quality::Draft, Quality::Good] {
        let f = quick(&s, (64, 36), q);
        assert!(f.done);
    }
    assert!(image(&s, 64, 36).iter().all(|c| finite(*c)));
}

/// 64 blobs fuse; the 65th sharing their parent starts a field of its own.
#[test]
fn sixty_four_blob_limit() {
    let scene = |n: usize| {
        let mut s = empty(Camera::look_at(Vec3::new(0.0, 0.0, 8.0), Vec3::ZERO, 40.0));
        // Far apart, but for the last two: a bridge if they fuse.
        for i in 0..n - 2 {
            blob(
                &mut s,
                1.0,
                place(Vec3::new(-10.0 * i as f32, 0.0, 0.0), 1.0),
                matte(RED),
            );
        }
        for x in [100.0, 101.6] {
            blob(&mut s, 1.0, place(Vec3::new(x, 0.0, 0.0), 1.0), matte(RED));
        }
        let kids: Vec<_> = (0..3)
            .map(|i| {
                let b = blob(
                    &mut s,
                    1.0,
                    place(Vec3::new(0.0, 0.0, -20.0 - i as f32), 1.0),
                    matte(GREY),
                );
                (b, crate::scene::Combine::Normal)
            })
            .collect();
        group_of(&mut s, Transform::default(), &kids);
        s
    };
    let sizes = |s: &Scene| {
        let lay = s.layout();
        blob::sets(s, &lay, |_| true)
            .iter()
            .map(|set| (set.members.len(), set.blobs.len()))
            .collect::<Vec<_>>()
    };
    let s = scene(64);
    assert_eq!(sizes(&s), [(64, 64), (3, 3)]);
    assert!(
        Tracer::new(&s, (8, 8)).nearest_hit(&down(100.8)).is_some(),
        "fused"
    );
    let s = scene(65);
    assert_eq!(sizes(&s), [(64, 64), (1, 1), (3, 3)]);
    let t = Tracer::new(&s, (8, 8));
    assert!(t.nearest_hit(&down(100.8)).is_none(), "the 65th is apart");
    assert!(t.nearest_hit(&down(101.6)).is_some());
    // Hidden blobs aren't in any set.
    let mut s = scene(65);
    s.objects[0].visible = false;
    let lay = s.layout();
    let shown = blob::sets(&s, &lay, |i| lay.shown[i]);
    assert_eq!(
        shown.iter().map(|x| x.members.len()).collect::<Vec<_>>(),
        [64, 3]
    );
}

/// The reference scene and eight fused blobs (glass, chrome and gold),
/// 1920×1080 Good. `cargo test --release --lib blob_speed -- --ignored
/// --nocapture`.
#[test]
#[ignore]
fn blob_speed() {
    let mut s = reference_scene();
    let mut kids = Vec::new();
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::TAU / 8.0;
        let m = preset(["Glass", "Chrome", "Gold"][i % 3]).unwrap();
        let b = blob(
            &mut s,
            0.8 + 0.15 * (i % 4) as f32,
            place(
                Vec3::new(a.cos() * 0.9, 1.6 + 0.3 * a.sin(), a.sin() * 0.6),
                0.8,
            ),
            m,
        );
        kids.push((b, crate::scene::Combine::Normal));
    }
    group_of(&mut s, Transform::default(), &kids);
    let took = timed(&s);
    eprintln!("reference + 8 fused blobs, 1920x1080 Good: {took:?}");
    let took = timed(&packed_64());
    eprintln!("64 packed fused blobs, 1920x1080 Good: {took:?}");
    // What a drag costs the preview: the set's mesh, made afresh.
    let lay = s.layout();
    for n in [8, 64] {
        let mut s = s.clone();
        while s.objects.len() < lay.world.len() + n - 8 {
            let k = s.objects.len() as f32;
            let b = blob(
                &mut s,
                1.0,
                place(Vec3::new(k * 0.4 - 12.0, 1.0, 0.0), 0.6),
                preset("Gold").unwrap(),
            );
            let g = s
                .objects
                .iter()
                .find(|o| matches!(o.kind, ObjectKind::Shape(Shape::Blob { .. })))
                .and_then(|o| o.parent);
            s.get_mut(b).unwrap().parent = g;
        }
        let set = blob::sets(&s, &s.layout(), |_| true).remove(0);
        let t = Instant::now();
        let m = crate::geom::blob_mesh::blob_mesh(&set.blobs);
        eprintln!(
            "{} blobs: mesh {:?}, {} triangles",
            set.blobs.len(),
            t.elapsed(),
            m.tri.len()
        );
    }
}

/// R79: a fused set is one member of its group's solid, with its first
/// blob's Combine: two blobs on a cube's top cut it, bridge and all, though
/// the second is marked Normal.
#[test]
fn blob_set_is_one_csg_member() {
    use crate::scene::Combine::{Cuts, Joins, Normal};
    let mut s = empty(Camera::look_at(Vec3::new(0.0, 4.0, 6.0), Vec3::ZERO, 40.0));
    let cube = add(&mut s, Shape::Cube, place(Vec3::ZERO, 1.0), matte(RED));
    let a = blob(
        &mut s,
        1.0,
        place(Vec3::new(-0.8, 1.0, 0.0), 1.0),
        matte(GREEN),
    );
    let b = blob(
        &mut s,
        1.0,
        place(Vec3::new(0.8, 1.0, 0.0), 1.0),
        matte(GREY),
    );
    group_of(
        &mut s,
        Transform::default(),
        &[(cube, Joins), (a, Cuts), (b, Normal)],
    );
    let t = Tracer::new(&s, (64, 36));
    // The bridge's underside (field 0.25 a little under the top), cut.
    let (id, h, _) = t.nearest_detail(&down(0.0)).expect("the cut floor");
    assert_eq!(id, a, "the cutter's");
    assert!(h.t > 4.0 && h.t < 4.1, "{}", h.t);
    assert!(h.n.y > 0.9, "facing up out of the cut: {}", h.n);
    // Under a blob: down to its own depth, √½.
    let (_, h, _) = t.nearest_detail(&down(0.8)).unwrap();
    assert!((h.t - (4.0 + 0.5f32.sqrt())).abs() < 1e-2, "{}", h.t);
    // The rest of the top is the cube's.
    let (id, h, _) = t.nearest_detail(&down_at(0.0, 0.8)).unwrap();
    assert!(id == cube && (h.t - 4.0).abs() < 1e-4);
    assert!(image(&s, 32, 18).iter().all(|c| finite(*c)));
}

/// A tree's leaf triangles (tag 1) take its `leaves` material and its
/// bark the object's: in colour, and in how much light gets through.
#[test]
fn tree_tags_pick_leaves_material() {
    use crate::scene::TreeSpec;
    let blue = [0.03, 0.03, 0.8];
    let scene = |leaves: Material| {
        let mut s = empty(Camera::look_at(
            Vec3::new(0.0, 3.0, 20.0),
            Vec3::new(0.0, 3.0, 0.0),
            40.0,
        ));
        let tree = TreeSpec {
            leaves,
            ..TreeSpec::default()
        };
        s.add(ObjectKind::Tree(tree), Transform::default(), matte(blue));
        Tracer::new(&s, (8, 8))
    };
    let near = |a: Rgb, b: Rgb| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4);
    let down = |x: f32, z: f32| Ray {
        o: Vec3::new(x, 20.0, z),
        d: Vec3::NEG_Y,
    };
    let grid =
        || (0..21).flat_map(|i| (0..21).map(move |j| (i as f32 * 0.3 - 3.0, j as f32 * 0.3 - 3.0)));
    let t = scene(matte(RED));
    let (mut leaf, mut bark) = (0, 0);
    for (x, z) in grid() {
        let r = down(x, z);
        let Some((_, h, _)) = t.nearest_detail(&r) else {
            continue;
        };
        let c = t.hit_colour(&r).unwrap();
        match h.tag {
            1 => {
                leaf += 1;
                assert!(near(c, RED), "leaf {c:?}");
            }
            _ => {
                bark += 1;
                assert!(near(c, blue), "bark {c:?}");
            }
        }
    }
    assert!(leaf > 50 && bark > 0, "{leaf} leaf, {bark} bark hits");
    // The trunk, low down, is bark.
    let side = Ray {
        o: Vec3::new(0.0, 0.5, 10.0),
        d: Vec3::NEG_Z,
    };
    assert_eq!(t.nearest_detail(&side).unwrap().1.tag, 0);
    assert!(near(t.hit_colour(&side).unwrap(), blue));
    // See-through white leaves pass the light their first surface meets;
    // opaque ones and the bark stop it.
    let clear = Material {
        clear: 1.0,
        ..matte([1.0; 3])
    };
    let (see, solid) = (scene(clear), scene(matte(RED)));
    let mut passed = 0;
    for (x, z) in grid() {
        let r = down(x, z);
        let Some((_, h, _)) = see.nearest_detail(&r) else {
            continue;
        };
        let k = see.transmit(&r, h.t + 1e-3)[0];
        let opaque = solid.transmit(&r, h.t + 1e-3)[0];
        assert!(opaque < 1e-4, "opaque leaves pass {opaque}");
        if h.tag == 1 {
            assert!(k > 0.99, "a clear leaf passes {k}");
            passed += 1;
        } else {
            assert!(k < 1e-4, "bark passes {k}");
        }
    }
    assert!(passed > 50);
}

/// 50 default leafy trees (one shared mesh) on a 256 Hills terrain,
/// 1920×1080 Good. `cargo test --release --lib forest_speed -- --ignored
/// --nocapture`.
#[test]
#[ignore]
fn forest_speed() {
    use crate::scene::TreeSpec;
    let s = forest();
    // One mesh between them: the same spec is the same geometry.
    let trees: Vec<_> = s
        .objects
        .iter()
        .filter(|o| matches!(o.kind, ObjectKind::Tree(_)))
        .collect();
    assert_eq!(trees.len(), 50);
    let kind = ObjectKind::Tree(TreeSpec::default());
    let start = Instant::now();
    let Some(crate::geom::Geom::Mesh(m)) = crate::geom::geom_of(&kind) else {
        panic!("a tree is a mesh")
    };
    let mesh = start.elapsed();
    let start = Instant::now();
    m.bvh();
    let bvh = start.elapsed();
    for o in &trees {
        let Some(crate::geom::Geom::Mesh(g)) = crate::geom::geom_of(&o.kind) else {
            panic!()
        };
        assert!(std::sync::Arc::ptr_eq(&g, &m));
    }
    let took = timed(&s);
    eprintln!(
        "50 trees on a terrain, 1920x1080 Good: tree mesh {mesh:?} ({} tris), bvh {bvh:?}, render {took:?}",
        m.mesh.tri.len()
    );
    assert!(took <= Duration::from_secs(60), "took {took:?}");
}

/// A 256 Hills terrain, 20 × 2 × 20, with 50 default leafy trees standing
/// on it in rough rows, seen from its near edge.
fn forest() -> Scene {
    use crate::scene::TreeSpec;
    let mut s = crate::scene::new_scene();
    s.objects.clear();
    let h = crate::terrain::generate::generate(crate::terrain::Style::Hills, 256, 0.5, 1);
    let size = Vec3::new(20.0, 2.0, 20.0);
    s.add(
        terrain_kind(&h, crate::scene::TerrainLook::default()),
        Transform {
            size,
            ..Transform::default()
        },
        matte(GREY),
    );
    let wood = preset("Wood").unwrap();
    for k in 0..50u32 {
        let (i, j) = ((k % 10) as f32, (k / 10) as f32);
        let wob = |n: u32| (sample::hash(k * 7 + n) % 1000) as f32 / 1000.0 - 0.5;
        let x = -15.75 + i * 3.5 + wob(1) * 1.5;
        let z = -14.0 + j * 5.5 + wob(2) * 2.0;
        let y = h.sample(x / size.x, z / size.z) * size.y;
        s.add(
            ObjectKind::Tree(TreeSpec::default()),
            Transform {
                pos: Vec3::new(x, y, z),
                turn: Vec3::new(0.0, (k * 37 % 360) as f32, 0.0),
                ..Transform::default()
            },
            wood.clone(),
        );
    }
    s.camera = Camera::look_at(Vec3::new(0.0, 7.0, 26.0), Vec3::new(0.0, 2.5, 0.0), 50.0);
    s
}

/// Writes the forest and each kind of tree as PNGs to `SAF3D_TREE_PNG`
/// (a folder), to look at. `SAF3D_TREE_PNG=/tmp/x cargo test --release
/// --lib tree_pictures -- --ignored`.
#[test]
#[ignore]
fn tree_pictures() {
    use crate::scene::{TreeKind, TreeSpec};
    let Some(dir) = std::env::var_os("SAF3D_TREE_PNG") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    let save = |s: &Scene, name: &str, size: (u32, u32)| {
        let f = quick(s, size, Quality::Good);
        let png = crate::io::png::encode_png(f.w, f.h, &f.rgba);
        std::fs::write(dir.join(name), png).unwrap();
    };
    save(&forest(), "forest.png", (960, 540));
    for kind in [TreeKind::Leafy, TreeKind::Conifer, TreeKind::Palm] {
        let mut s = crate::scene::new_scene();
        s.objects
            .retain(|o| matches!(o.kind, ObjectKind::Shape(Shape::Ground)));
        s.add(
            ObjectKind::Tree(TreeSpec {
                kind,
                ..TreeSpec::default()
            }),
            Transform::default(),
            preset("Wood").unwrap(),
        );
        s.camera = Camera::look_at(Vec3::new(0.0, 3.5, 12.0), Vec3::new(0.0, 3.0, 0.0), 45.0);
        save(&s, &format!("{kind:?}.png"), (480, 480));
    }
}

/// A tree joined in a group with a cube cutting its foot away: leaf hits
/// through the solid still read the leaves material, bark the bark's, and
/// the cut trunk is gone. A leaves recolour reaches the next trace while
/// the mesh stays the cached one.
#[test]
fn tree_in_csg_keeps_leaves_material() {
    use crate::scene::Combine::{Cuts, Joins};
    use crate::scene::TreeSpec;
    let blue = [0.03, 0.03, 0.8];
    let green = [0.03, 0.8, 0.03];
    let build = |leaves: Rgb| {
        let mut s = empty(Camera::look_at(
            Vec3::new(0.0, 3.0, 20.0),
            Vec3::new(0.0, 3.0, 0.0),
            40.0,
        ));
        let spec = TreeSpec {
            leaves: matte(leaves),
            ..TreeSpec::default()
        };
        let tree = s.add(ObjectKind::Tree(spec), Transform::default(), matte(blue));
        let cube = add(
            &mut s,
            Shape::Cube,
            place(Vec3::new(0.0, 0.5, 0.0), 1.0),
            matte(GREY),
        );
        group_of(&mut s, Transform::default(), &[(tree, Joins), (cube, Cuts)]);
        s
    };
    let near = |a: Rgb, b: Rgb| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4);
    let down = |x: f32, z: f32| Ray {
        o: Vec3::new(x, 20.0, z),
        d: Vec3::NEG_Y,
    };
    let side = |y: f32| Ray {
        o: Vec3::new(0.0, y, 10.0),
        d: Vec3::NEG_Z,
    };
    let s = build(RED);
    let t = Tracer::new(&s, (8, 8));
    let mut leaf = 0;
    for i in 0..21 {
        for j in 0..21 {
            let r = down(i as f32 * 0.3 - 3.0, j as f32 * 0.3 - 3.0);
            let Some((_, h, _)) = t.nearest_detail(&r) else {
                continue;
            };
            if h.tag == 1 {
                leaf += 1;
                assert!(near(t.hit_colour(&r).unwrap(), RED));
            }
        }
    }
    assert!(leaf > 50, "{leaf} leaf hits through the solid");
    // The foot (y < 1.5) is cut away; above it the trunk is bark.
    assert!(t.nearest_detail(&side(0.5)).is_none(), "the foot is cut");
    let (_, h, _) = t.nearest_detail(&side(2.0)).unwrap();
    assert_eq!(h.tag, 0);
    assert!(near(t.hit_colour(&side(2.0)).unwrap(), blue));
    // Recoloured leaves: the same cached mesh, the new colour.
    let s2 = build(green);
    let (Some(crate::geom::Geom::Mesh(a)), Some(crate::geom::Geom::Mesh(b))) = (
        crate::geom::geom_of(&s.objects[0].kind),
        crate::geom::geom_of(&s2.objects[0].kind),
    ) else {
        panic!("a tree is a mesh")
    };
    assert!(std::sync::Arc::ptr_eq(&a, &b));
    let t2 = Tracer::new(&s2, (8, 8));
    let r = (0..21)
        .flat_map(|i| (0..21).map(move |j| (i, j)))
        .map(|(i, j)| down(i as f32 * 0.3 - 3.0, j as f32 * 0.3 - 3.0))
        .find(|r| t2.nearest_detail(r).is_some_and(|(_, h, _)| h.tag == 1))
        .expect("a leaf hit");
    assert!(near(t2.hit_colour(&r).unwrap(), green));
}
