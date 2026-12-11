use super::*;
use crate::io::png::encode_png;
use glam::Vec3;

fn grey16(w: u32, h: u32, f: impl Fn(u32, u32) -> u16) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(png::ColorType::Grayscale);
        e.set_depth(png::BitDepth::Sixteen);
        let mut wr = e.write_header().unwrap();
        let data: Vec<u8> = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .flat_map(|(x, y)| f(x, y).to_be_bytes())
            .collect();
        wr.write_image_data(&data).unwrap();
    }
    out
}

fn rgb8(w: u32, h: u32, px: [u8; 3]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(png::ColorType::Rgb);
        e.set_depth(png::BitDepth::Eight);
        let mut wr = e.write_header().unwrap();
        let data: Vec<u8> = (0..w * h).flat_map(|_| px).collect();
        wr.write_image_data(&data).unwrap();
    }
    out
}

#[test]
fn png16_round_trip() {
    let g = Heights {
        res: 3,
        h: vec![0.0, 0.5, 1.0, 0.25, 0.75, 0.0, 1.0, 0.5, 0.1],
    };
    let back = Heights::from_png16(&g.to_png16()).unwrap();
    assert_eq!(back.res, 3);
    for (a, b) in g.h.iter().zip(&back.h) {
        assert!((a - b).abs() <= 1.0 / 65535.0, "{a} {b}");
    }
}

#[test]
fn from_png16_refuses_8bit_and_nonsquare() {
    assert!(Heights::from_png16(&rgb8(4, 4, [9, 9, 9])).is_none());
    assert!(Heights::from_png16(&encode_png(4, 4, &[0; 64])).is_none());
    assert!(Heights::from_png16(&grey16(4, 3, |_, _| 7)).is_none());
    assert!(Heights::from_png16(&grey16(4, 4, |_, _| 7)).is_some());
    assert!(Heights::from_png16(b"junk").is_none());
}

#[test]
fn import_any_image_shape() {
    let g = Heights::from_image(&rgb8(300, 200, [10, 200, 30])).unwrap();
    assert_eq!(g.res, 200);
    assert_eq!(g.h.len(), 200 * 200);
    let want = (0.2126 * 10.0 + 0.7152 * 200.0 + 0.0722 * 30.0) / 255.0;
    assert!((g.h[5000] - want).abs() < 0.01);

    let g = Heights::from_image(&grey16(64, 64, |x, _| (x * 1000) as u16)).unwrap();
    assert_eq!(g.res, 128);
    assert!(g.h.iter().all(|v| (0.0..=1.0).contains(v)));
    assert!(g.at(127, 5) > g.at(0, 5));

    let g = Heights::from_image(&encode_png(
        2,
        2,
        &[0, 0, 0, 255, 255, 255, 255, 255, 9, 9, 9, 255, 1, 1, 1, 255],
    ))
    .unwrap();
    assert_eq!(g.res, 128);

    let white = encode_png(150, 150, &vec![255; 150 * 150 * 4]);
    let g = Heights::from_image(&white).unwrap();
    assert!(g.h.iter().all(|v| (v - 1.0).abs() < 0.001));

    assert!(Heights::from_image(b"garbage bytes").is_none());
    assert!(Heights::from_image(&[]).is_none());
}

#[test]
fn sample_bilinear_and_clamped() {
    let g = Heights {
        res: 2,
        h: vec![0.0, 1.0, 0.5, 0.25],
    };
    assert_eq!(g.sample(-1.0, -1.0), 0.0);
    assert_eq!(g.sample(1.0, -1.0), 1.0);
    assert_eq!(g.sample(-1.0, 1.0), 0.5);
    assert_eq!(g.sample(1.0, 1.0), 0.25);
    assert!((g.sample(0.0, 0.0) - 0.4375).abs() < 1e-6);
    assert_eq!(g.sample(-5.0, -9.0), 0.0);
    assert_eq!(g.sample(7.0, 7.0), 0.25);
}

#[test]
fn normal_of_slope() {
    let res = 17;
    let mut g = Heights::flat(res, 0.0);
    for j in 0..res {
        for i in 0..res {
            g.h[(j * res + i) as usize] = i as f32 / (res - 1) as f32;
        }
    }
    let n = g.normal(0.1, 0.2, Vec3::new(2.0, 1.0, 2.0));
    let want = Vec3::new(-0.5, 1.0, 0.0).normalize();
    assert!((n - want).length() < 1e-4, "{n}");
    assert!((Heights::flat(8, 0.3).normal(0.0, 0.0, Vec3::ONE) - Vec3::Y).length() < 1e-6);
}

#[test]
fn resample_keeps_shape() {
    let bump = |res: u32| {
        let mut g = Heights::flat(res, 0.0);
        for j in 0..res {
            for i in 0..res {
                let x = -1.0 + 2.0 * i as f32 / (res - 1) as f32;
                let z = -1.0 + 2.0 * j as f32 / (res - 1) as f32;
                g.h[(j * res + i) as usize] = (-(x * x + z * z) * 2.0).exp();
            }
        }
        g
    };
    let a = bump(256);
    let back = a.resample(128).resample(256);
    assert_eq!(back.res, 256);
    for (p, q) in a.h.iter().zip(&back.h) {
        assert!((p - q).abs() < 0.02);
    }
}

#[test]
fn load_and_keep_through_assets() {
    crate::io::assets::test_dir();
    let mut g = Heights::flat(4, 0.25);
    g.h[5] = 0.9;
    let name = keep(&g).unwrap();
    let a = load(&name).unwrap();
    assert_eq!(a.res, 4);
    assert!((a.h[5] - 0.9).abs() < 1e-4);
    assert!(Arc::ptr_eq(&a, &load(&name).unwrap()));
    assert!(load("0000000000000000-1.png").is_none());
}

#[test]
fn enums_in_copy_order() {
    assert_eq!(Brush::ALL.len(), 5);
    assert_eq!(Brush::ALL[0], Brush::Raise);
    assert_eq!(Style::ALL.len(), 6);
    assert_eq!(Style::ALL[5], Style::Terraces);
}

#[test]
fn keep_and_remember_seeds_the_load_cache() {
    crate::io::assets::test_dir();
    let mut h = super::generate::generate(Style::Ridges, 33, 0.4, 5);
    h.h[7] = 0.123_456_7;
    let (name, a) = super::keep_and_remember(h).unwrap();
    let disk = Heights::from_png16(&std::fs::read(assets::path(&name).unwrap()).unwrap()).unwrap();
    assert_eq!(*a, disk, "remembered as the file holds it");
    let b = super::load(&name).unwrap();
    assert!(std::sync::Arc::ptr_eq(&a, &b), "served from the cache");
}
