//! Move, turn and size gizmos: screen polylines to draw and hit, and the
//! drag maths. Every gizmo is a constant 90 screen pixels long.
//!
//! A gizmo edits an object's own (local) Transform. `frame` is the world
//! matrix that Transform is in (its group's; identity at the top): the
//! gizmo sits at the object's world place and its move and turn axes are
//! the frame's.

use crate::scene::Transform;
use crate::view::View;
use glam::{Mat3, Mat4, Vec3};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Handle {
    Body,
    /// 0 x, 1 y, 2 z (world axes).
    Axis(usize),
    Ring(usize),
    /// The object's own axis.
    SizeBox(usize),
    SizeAll,
    /// The Terrain tool's brush circle (drawn, never dragged).
    Brush,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Move,
    Turn,
    Size,
}

const LEN: f32 = 90.0;
const RING_R: f32 = 70.0;
const NEAR: f32 = 8.0;
const BODY: f32 = 12.0;
const BOX: f32 = 7.0;

const AXES: [Vec3; 3] = [Vec3::X, Vec3::Y, Vec3::Z];

/// World length of one screen pixel at world point `p`'s depth.
fn world_per_px(p: Vec3, view: &View, win: (f32, f32)) -> f32 {
    let c = view.to_screen(p, win).unwrap_or((win.0 / 2.0, win.1 / 2.0));
    let r0 = view.ray_at(c, win);
    let r1 = view.ray_at((c.0 + 1.0, c.1), win);
    let t = (p - r0.o).dot(r0.d).abs().max(1e-3);
    (r1.d - r0.d).length() * t
}

/// Local direction `d` as a world unit vector through `frame`.
fn world_dir(frame: &Mat4, d: Vec3) -> Vec3 {
    frame.transform_vector3(d).normalize_or(d)
}

fn rotation(t: &Transform) -> Mat3 {
    Mat3::from_rotation_z(t.turn.z.to_radians())
        * Mat3::from_rotation_x(t.turn.x.to_radians())
        * Mat3::from_rotation_y(t.turn.y.to_radians())
}

fn square(c: (f32, f32), r: f32) -> Vec<(f32, f32)> {
    vec![
        (c.0 - r, c.1 - r),
        (c.0 + r, c.1 - r),
        (c.0 + r, c.1 + r),
        (c.0 - r, c.1 + r),
        (c.0 - r, c.1 - r),
    ]
}

pub fn handles(
    mode: Mode,
    at: &Transform,
    frame: &Mat4,
    view: &View,
    win: (f32, f32),
) -> Vec<(Handle, Vec<(f32, f32)>)> {
    let mut out = Vec::new();
    let pos = frame.transform_point3(at.pos);
    let Some(c) = view.to_screen(pos, win) else {
        return out;
    };
    let k = world_per_px(pos, view, win);
    match mode {
        Mode::Move => {
            for (i, a) in AXES.iter().enumerate() {
                let a = world_dir(frame, *a);
                if let Some(tip) = view.to_screen(pos + a * (LEN * k), win) {
                    out.push((Handle::Axis(i), vec![c, tip]));
                }
            }
            out.push((Handle::Body, square(c, BODY)));
        }
        Mode::Turn => {
            for (i, a) in AXES.iter().enumerate() {
                let a = world_dir(frame, *a);
                let u = a.any_orthonormal_vector();
                let v = a.cross(u);
                let pts: Vec<_> = (0..=48)
                    .filter_map(|n| {
                        let th = n as f32 / 48.0 * std::f32::consts::TAU;
                        let p = pos + (u * th.cos() + v * th.sin()) * (RING_R * k);
                        view.to_screen(p, win)
                    })
                    .collect();
                if pts.len() > 1 {
                    out.push((Handle::Ring(i), pts));
                }
            }
        }
        Mode::Size => {
            let r = rotation(at);
            for (i, a) in AXES.iter().enumerate() {
                let a = world_dir(frame, r * *a);
                if let Some(tip) = view.to_screen(pos + a * (LEN * k), win) {
                    let mut line = vec![c, tip];
                    line.extend(square(tip, BOX));
                    out.push((Handle::SizeBox(i), line));
                }
            }
            out.push((Handle::SizeAll, square(c, BODY)));
        }
    }
    out
}

fn seg_dist(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;
    let t = if l2 < 1e-9 {
        0.0
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0)
    };
    ((p.0 - a.0 - t * dx).powi(2) + (p.1 - a.1 - t * dy).powi(2)).sqrt()
}

fn inside(poly: &[(f32, f32)], p: (f32, f32)) -> bool {
    // Body and SizeAll are axis-aligned squares.
    let (x0, x1) = (poly[0].0, poly[1].0);
    let (y0, y1) = (poly[0].1, poly[2].1);
    p.0 >= x0 && p.0 <= x1 && p.1 >= y0 && p.1 <= y1
}

pub fn hit(
    mode: Mode,
    at: &Transform,
    frame: &Mat4,
    view: &View,
    win: (f32, f32),
    p: (f32, f32),
) -> Option<Handle> {
    // Handles come before the body/size-all square, so they win.
    let all = handles(mode, at, frame, view, win);
    for (h, line) in &all {
        if matches!(h, Handle::Body | Handle::SizeAll) {
            continue;
        }
        if line.windows(2).any(|w| seg_dist(p, w[0], w[1]) <= NEAR) {
            return Some(*h);
        }
    }
    all.iter()
        .find(|(h, l)| matches!(h, Handle::Body | Handle::SizeAll) && inside(l, p))
        .map(|(h, _)| *h)
}

/// Parameter along the line `o + t d` (d unit) nearest the ray `r`.
fn along(o: Vec3, d: Vec3, r: &crate::trace::ray::Ray) -> Option<f32> {
    let w = o - r.o;
    let b = d.dot(r.d);
    let denom = 1.0 - b * b;
    if denom < 1e-6 {
        return None;
    }
    Some((b * r.d.dot(w) - d.dot(w)) / denom)
}

fn euler(m: Mat3) -> Vec3 {
    let sa = m.col(1).z.clamp(-1.0, 1.0);
    let a = sa.asin();
    let (b, c) = if sa.abs() > 0.99999 {
        (0.0, m.col(0).y.atan2(m.col(0).x))
    } else {
        (
            (-m.col(0).z).atan2(m.col(2).z),
            (-m.col(1).x).atan2(m.col(1).y),
        )
    };
    Vec3::new(a, b, c).map(f32::to_degrees).to_array().into()
}

/// World move `d` as a move of the local position, in `frame`.
fn local_move(frame: &Mat4, d: Vec3) -> Vec3 {
    if *frame == Mat4::IDENTITY {
        d
    } else {
        frame.inverse().transform_vector3(d)
    }
}

#[allow(clippy::too_many_arguments)]
pub fn drag(
    _mode: Mode,
    h: Handle,
    start: &Transform,
    frame: &Mat4,
    view: &View,
    win: (f32, f32),
    from: (f32, f32),
    to: (f32, f32),
) -> Transform {
    let mut out = start.clone();
    let (rf, rt) = (view.ray_at(from, win), view.ray_at(to, win));
    let pos = frame.transform_point3(start.pos);
    match h {
        // Level across the world, at the object's world height.
        Handle::Body => {
            let hit = |r: &crate::trace::ray::Ray| {
                (r.d.y.abs() > 1e-6)
                    .then(|| (pos.y - r.o.y) / r.d.y)
                    .filter(|t| *t > 0.0)
                    .map(|t| r.at(t))
            };
            if let (Some(a), Some(b)) = (hit(&rf), hit(&rt)) {
                out.pos += local_move(frame, Vec3::new(b.x - a.x, 0.0, b.z - a.z));
            }
        }
        Handle::Axis(i) => {
            let dir = world_dir(frame, AXES[i]);
            if let (Some(a), Some(b)) = (along(pos, dir, &rf), along(pos, dir, &rt)) {
                out.pos += local_move(frame, dir * (b - a));
            }
        }
        // About the frame's axis; a mirrored frame turns the other way.
        Handle::Ring(i) => {
            if let Some(c) = view.to_screen(pos, win) {
                let ang = |p: (f32, f32)| (p.1 - c.1).atan2(p.0 - c.0);
                let mut d = ang(to) - ang(from);
                d = (d + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
                    - std::f32::consts::PI;
                // Screen y points down: a turn that looks anticlockwise from
                // the +axis side is a decreasing screen angle.
                let toward = world_dir(frame, AXES[i]).dot(view.ray_at(c, win).d) < 0.0;
                let d = if toward { -d } else { d };
                let d = if frame.determinant() < 0.0 { -d } else { d };
                let w = Mat3::from_axis_angle(AXES[i], d);
                out.turn = euler(w * rotation(start));
            }
        }
        Handle::SizeBox(i) => {
            let dir = world_dir(frame, rotation(start) * AXES[i]);
            if let (Some(a), Some(b)) = (along(pos, dir, &rf), along(pos, dir, &rt))
                && a.abs() > 1e-4
            {
                let mut s = start.size;
                s[i] *= (b / a).max(0.01);
                out.set_size(s);
            }
        }
        Handle::SizeAll => {
            if let Some(c) = view.to_screen(pos, win) {
                let dist = |p: (f32, f32)| ((p.0 - c.0).powi(2) + (p.1 - c.1).powi(2)).sqrt();
                if dist(from) > 1e-3 {
                    out.set_size(start.size * (dist(to) / dist(from)).max(0.01));
                }
            }
        }
        Handle::Brush => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIN: (f32, f32) = (800.0, 600.0);
    /// The top-level frame.
    const I: Mat4 = Mat4::IDENTITY;

    fn view() -> View {
        View {
            target: Vec3::ZERO,
            yaw: 20.0,
            pitch: 25.0,
            dist: 10.0,
            fov: 50.0,
            through: None,
        }
    }

    fn at() -> Transform {
        Transform {
            pos: Vec3::new(1.0, 2.0, -1.0),
            ..Transform::default()
        }
    }

    fn scr(p: Vec3) -> (f32, f32) {
        view().to_screen(p, WIN).unwrap()
    }

    fn rot(t: &Transform) -> Mat3 {
        Mat3::from_mat4(t.matrix() * glam::Mat4::from_scale(t.size.recip()))
    }

    #[test]
    fn body_drag_keeps_height() {
        let a = at();
        let from = scr(a.pos);
        let t = drag(
            Mode::Move,
            Handle::Body,
            &a,
            &I,
            &view(),
            WIN,
            from,
            (from.0 + 60.0, from.1 + 30.0),
        );
        assert!((t.pos.y - a.pos.y).abs() < 1e-4);
        assert!((t.pos - a.pos).length() > 0.1);
    }

    #[test]
    fn axis_drag_moves_only_that_axis() {
        let a = at();
        let from = scr(a.pos + Vec3::X);
        let to = scr(a.pos + Vec3::X * 3.0);
        let t = drag(Mode::Move, Handle::Axis(0), &a, &I, &view(), WIN, from, to);
        assert!(
            (t.pos - (a.pos + Vec3::X * 2.0)).length() < 1e-3,
            "{:?}",
            t.pos
        );
    }

    #[test]
    fn ring_quarter_turn() {
        let a = Transform::default();
        let c = scr(a.pos);
        let t = drag(
            Mode::Turn,
            Handle::Ring(1),
            &a,
            &I,
            &view(),
            WIN,
            (c.0 + 100.0, c.1),
            (c.0, c.1 + 100.0),
        );
        let m = rot(&t);
        let ang = (m.x_axis.dot(Vec3::X)).clamp(-1.0, 1.0).acos().to_degrees();
        assert!((ang - 90.0).abs() < 1.0, "{ang}");
        assert!(m.y_axis.dot(Vec3::Y) > 0.999);
    }

    #[test]
    fn size_box_doubles_axis() {
        let a = at();
        let from = scr(a.pos + Vec3::X * 2.0);
        let to = scr(a.pos + Vec3::X * 4.0);
        let t = drag(
            Mode::Size,
            Handle::SizeBox(0),
            &a,
            &I,
            &view(),
            WIN,
            from,
            to,
        );
        assert!((t.size.x - 2.0).abs() < 1e-3, "{:?}", t.size);
        assert_eq!((t.size.y, t.size.z), (1.0, 1.0));
    }

    #[test]
    fn size_all_uniform() {
        let a = at();
        let c = scr(a.pos);
        let t = drag(
            Mode::Size,
            Handle::SizeAll,
            &a,
            &I,
            &view(),
            WIN,
            (c.0 + 50.0, c.1),
            (c.0 + 150.0, c.1),
        );
        assert!((t.size - Vec3::splat(3.0)).length() < 1e-4);
    }

    #[test]
    fn hit_prefers_handles_over_body() {
        let a = at();
        let c = scr(a.pos);
        // 10px along the x handle is inside the body square too.
        let tip = scr(a.pos + Vec3::X * 0.01);
        let dir = (tip.0 - c.0, tip.1 - c.1);
        let l = (dir.0 * dir.0 + dir.1 * dir.1).sqrt();
        let p = (c.0 + dir.0 / l * 10.0, c.1 + dir.1 / l * 10.0);
        assert_eq!(
            hit(Mode::Move, &a, &I, &view(), WIN, p),
            Some(Handle::Axis(0))
        );
        assert!(hit(Mode::Move, &a, &I, &view(), WIN, c).is_some());
    }

    #[test]
    fn euler_round_trips() {
        let t = Transform {
            turn: Vec3::new(30.0, -50.0, 70.0),
            ..Transform::default()
        };
        let e = euler(rotation(&t));
        assert!((e - t.turn).abs().max_element() < 0.01, "{e:?}");
    }

    #[test]
    fn miss_far_away() {
        let a = at();
        assert_eq!(hit(Mode::Move, &a, &I, &view(), WIN, (5.0, 5.0)), None);
        assert_eq!(hit(Mode::Turn, &a, &I, &view(), WIN, (5.0, 5.0)), None);
        assert_eq!(hit(Mode::Size, &a, &I, &view(), WIN, (5.0, 5.0)), None);
    }

    #[test]
    fn body_drag_in_a_turned_frame_keeps_world_height() {
        // A group turned 90° about x and sized 2: local y is world z.
        let frame = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0))
            * Mat4::from_rotation_x(90f32.to_radians())
            * Mat4::from_scale(Vec3::splat(2.0));
        let a = at();
        let w0 = frame.transform_point3(a.pos);
        let from = scr(w0);
        let t = drag(
            Mode::Move,
            Handle::Body,
            &a,
            &frame,
            &view(),
            WIN,
            from,
            (from.0 + 60.0, from.1 + 30.0),
        );
        let w1 = frame.transform_point3(t.pos);
        assert!((w1.y - w0.y).abs() < 1e-4, "{w0} -> {w1}");
        assert!((w1 - w0).length() > 0.1);
        // The handles start at its world place.
        let hs = handles(Mode::Move, &a, &frame, &view(), WIN);
        let c = scr(w0);
        assert!(hs.iter().all(|(_, l)| {
            let p = l[0];
            (p.0 - c.0).abs() < BODY + 0.1 && (p.1 - c.1).abs() < BODY + 0.1
        }));
    }
}
