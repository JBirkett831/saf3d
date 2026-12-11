//! The orbit edit view: a camera on a sphere around a target, with the maths
//! for picking rays and projecting points. Conventions match `Camera` and
//! `Tracer::camera_ray` exactly, so picking agrees with renders.

use crate::scene::Camera;
use crate::trace::ray::Ray;
use crate::ui::scene::FRAME;
use glam::{Mat4, Vec3};

/// The oval's open middle is the window's oval (`FRAME`) shrunk by this,
/// keeping the beads' ring clear.
const MIDDLE: f32 = 0.8;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Quick {
    Front,
    Top,
    Side,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub target: Vec3,
    /// Degrees, as `Camera`: 0 looks toward -z, positive turns toward +x.
    pub yaw: f32,
    /// Degrees, -89..89; positive looks up.
    pub pitch: f32,
    pub dist: f32,
    /// Vertical field of view, degrees.
    pub fov: f32,
    /// While looking through the camera: the render's aspect (w/h). The
    /// camera's `fov` then spans the render guide's height, not the
    /// window's, so the guide shows exactly what renders.
    pub through: Option<f32>,
}

const MIN_DIST: f32 = 0.05;
const MAX_DIST: f32 = 5000.0;

impl View {
    pub fn from_camera(c: &Camera) -> View {
        let dist = 10.0;
        View {
            target: c.pos + c.forward() * dist,
            yaw: c.yaw,
            pitch: c.pitch.clamp(-89.0, 89.0),
            dist,
            fov: c.fov,
            through: None,
        }
    }

    pub fn to_camera(&self) -> Camera {
        Camera {
            pos: self.pos(),
            yaw: self.yaw,
            pitch: self.pitch,
            fov: self.fov,
        }
    }

    /// tan of half the vertical angle the window spans.
    pub fn half_tan(&self, win: (f32, f32)) -> f32 {
        let t = (self.fov.to_radians() / 2.0).tan();
        match self.through {
            Some(aspect) => t * win.1 / render_frame_guide(win, aspect).3.max(1.0),
            None => t,
        }
    }

    /// (right, up, forward) for rays across the window: a pixel at
    /// (u, v) in -1..1 looks along `fwd + right·u + up·v`.
    pub fn basis(&self, win: (f32, f32)) -> (Vec3, Vec3, Vec3) {
        let (right, up, fwd) = self.to_camera().ray_basis(1.0);
        let k = self.half_tan(win) / (self.fov.to_radians() / 2.0).tan();
        (right * k * (win.0 / win.1), up * k, fwd)
    }

    fn pos(&self) -> Vec3 {
        self.target - self.cam_fwd() * self.dist
    }

    fn cam_fwd(&self) -> Vec3 {
        Camera {
            pos: Vec3::ZERO,
            yaw: self.yaw,
            pitch: self.pitch,
            fov: self.fov,
        }
        .forward()
    }

    pub fn orbit(&mut self, dyaw: f32, dpitch: f32) {
        self.yaw = (self.yaw + dyaw).rem_euclid(360.0);
        self.pitch = (self.pitch + dpitch).clamp(-89.0, 89.0);
    }

    /// Drag the scene by `d_screen` pixels: what was under the pointer stays under it.
    pub fn pan(&mut self, d_screen: (f32, f32), win: (f32, f32)) {
        let (right, up, _) = self.basis(win);
        let per_px = 2.0 * self.dist * self.half_tan(win) / win.1;
        self.target += (-right.normalize() * d_screen.0 + up.normalize() * d_screen.1) * per_px;
    }

    /// Scale the distance by `k` (< 1 zooms in), keeping the point of the
    /// target plane under `at` fixed on screen.
    pub fn zoom_at(&mut self, k: f32, at: (f32, f32), win: (f32, f32)) {
        let before = self.plane_point(at, win);
        self.dist = (self.dist * k).clamp(MIN_DIST, MAX_DIST);
        let after = self.plane_point(at, win);
        self.target += before - after;
    }

    /// Where the ray through `at` meets the plane through the target facing the camera.
    fn plane_point(&self, at: (f32, f32), win: (f32, f32)) -> Vec3 {
        let r = self.ray_at(at, win);
        let f = self.cam_fwd();
        r.at(self.dist / r.d.dot(f))
    }

    pub fn view_proj(&self, win: (f32, f32)) -> Mat4 {
        let near = (self.dist * 0.01).max(0.01);
        let far = self.dist * 100.0 + 1000.0;
        let fovy = 2.0 * self.half_tan(win).atan();
        Mat4::perspective_rh_gl(fovy, win.0 / win.1, near, far)
            * Mat4::look_to_rh(self.pos(), self.cam_fwd(), Vec3::Y)
    }

    pub fn ray_at(&self, at: (f32, f32), win: (f32, f32)) -> Ray {
        let (right, up, fwd) = self.basis(win);
        let u = 2.0 * at.0 / win.0 - 1.0;
        let v = 1.0 - 2.0 * at.1 / win.1;
        Ray {
            o: self.pos(),
            d: (fwd + right * u + up * v).normalize_or(fwd),
        }
    }

    /// Pixel position of a world point; `None` when it is behind the camera.
    pub fn to_screen(&self, p: Vec3, win: (f32, f32)) -> Option<(f32, f32)> {
        let (right, up, fwd) = self.basis(win);
        let c = p - self.pos();
        let z = c.dot(fwd);
        if z <= 1e-6 {
            return None;
        }
        let u = c.dot(right) / right.length_squared() / z;
        let v = c.dot(up) / up.length_squared() / z;
        Some(((u + 1.0) * 0.5 * win.0, (1.0 - v) * 0.5 * win.1))
    }

    /// Fit a bounding sphere in the oval's open middle of a `win` window
    /// (the circle inside it: the narrower way wins), looking at `centre`.
    pub fn frame(&mut self, centre: Vec3, radius: f32, win: (f32, f32)) {
        let aspect = (win.0 / win.1.max(1.0)).max(1e-3);
        let t = self.half_tan(win) * FRAME * MIDDLE * aspect.min(1.0);
        let half = t.atan();
        self.target = centre;
        self.dist = (radius.max(1e-3) / half.sin()).clamp(MIN_DIST, MAX_DIST);
    }

    /// Snap to a standard direction; target and distance are kept.
    pub fn quick(&mut self, q: Quick) {
        let (yaw, pitch) = match q {
            Quick::Front => (0.0, 0.0),
            Quick::Top => (self.yaw, -89.0),
            Quick::Side => (90.0, 0.0),
        };
        self.yaw = yaw;
        self.pitch = pitch;
    }
}

/// The biggest rectangle of `aspect` (w/h), centred, that fits in the oval's
/// open middle. Returns (x, y, w, h) in pixels.
pub fn render_frame_guide(win: (f32, f32), aspect: f32) -> (f32, f32, f32, f32) {
    let a = win.0 / 2.0 * FRAME * MIDDLE;
    let b = win.1 / 2.0 * FRAME * MIDDLE;
    // Corner (x, x/aspect) on the ellipse.
    let x = 1.0 / (1.0 / (a * a) + 1.0 / (aspect * aspect * b * b)).sqrt();
    let (w, h) = (2.0 * x, 2.0 * x / aspect);
    ((win.0 - w) / 2.0, (win.1 - h) / 2.0, w, h)
}

/// Where a `size` (w, h) render shows in the window: the guide for its shape.
pub fn render_rect(win: (f32, f32), size: (u32, u32)) -> (f32, f32, f32, f32) {
    render_frame_guide(win, size.0.max(1) as f32 / size.1.max(1) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIN: (f32, f32) = (1200.0, 800.0);

    fn view() -> View {
        View {
            target: Vec3::new(1.0, 2.0, -3.0),
            yaw: 30.0,
            pitch: 20.0,
            dist: 9.0,
            fov: 50.0,
            through: None,
        }
    }

    fn near(a: Vec3, b: Vec3, e: f32) -> bool {
        (a - b).length() < e
    }

    #[test]
    fn ray_at_centre_hits_target() {
        let v = view();
        let r = v.ray_at((WIN.0 / 2.0, WIN.1 / 2.0), WIN);
        assert!(near(r.at(v.dist), v.target, 1e-4));
    }

    #[test]
    fn to_screen_inverts_ray_at() {
        let v = view();
        for at in [(100.0, 80.0), (600.0, 400.0), (1100.0, 700.0)] {
            let p = v.ray_at(at, WIN).at(7.0);
            let s = v.to_screen(p, WIN).unwrap();
            assert!(
                (s.0 - at.0).abs() < 1e-2 && (s.1 - at.1).abs() < 1e-2,
                "{s:?}"
            );
            // The GL matrix agrees with the pixel maths.
            let c = v.view_proj(WIN) * p.extend(1.0);
            let (x, y) = (c.x / c.w, c.y / c.w);
            assert!(((x + 1.0) * 0.5 * WIN.0 - at.0).abs() < 1e-1);
            assert!(((1.0 - y) * 0.5 * WIN.1 - at.1).abs() < 1e-1);
        }
        assert!(v.to_screen(v.pos() - v.cam_fwd(), WIN).is_none());
    }

    #[test]
    fn looking_through_the_guide_is_the_render() {
        for win in [WIN, (800.0, 800.0), (500.0, 900.0)] {
            for (rw, rh) in [(1920u32, 1080u32), (1080, 1080), (600, 900)] {
                let aspect = rw as f32 / rh as f32;
                let cam = Camera {
                    pos: Vec3::new(4.0, 2.0, 9.0),
                    yaw: -35.0,
                    pitch: 12.0,
                    fov: 45.0,
                };
                let mut v = View::from_camera(&cam);
                v.through = Some(aspect);
                assert_eq!(v.to_camera().fov, cam.fov, "the real fov is kept");
                let (x, y, w, h) = render_rect(win, (rw, rh));
                // The render camera's corner rays, as the tracer makes them.
                let (right, up, fwd) = cam.ray_basis(aspect);
                for (u, vv, corner) in [
                    (-1.0, 1.0, (x, y)),
                    (1.0, 1.0, (x + w, y)),
                    (-1.0, -1.0, (x, y + h)),
                    (1.0, -1.0, (x + w, y + h)),
                ] {
                    let p = cam.pos + (fwd + right * u + up * vv) * 5.0;
                    let s = v.to_screen(p, win).unwrap();
                    assert!(
                        (s.0 - corner.0).abs() < 1.0 && (s.1 - corner.1).abs() < 1.0,
                        "{win:?} {rw}x{rh}: {s:?} vs {corner:?}"
                    );
                    // Drawing and picking agree with it.
                    let c = v.view_proj(win) * p.extend(1.0);
                    let (gx, gy) = (c.x / c.w, c.y / c.w);
                    assert!(((gx + 1.0) * 0.5 * win.0 - corner.0).abs() < 1.0);
                    assert!(((1.0 - gy) * 0.5 * win.1 - corner.1).abs() < 1.0);
                    let r = v.ray_at(corner, win);
                    assert!(r.d.angle_between((p - cam.pos).normalize()) < 1e-3);
                }
            }
        }
    }

    #[test]
    fn pitch_clamped() {
        let mut v = view();
        v.orbit(0.0, 500.0);
        assert_eq!(v.pitch, 89.0);
        v.orbit(0.0, -1000.0);
        assert_eq!(v.pitch, -89.0);
    }

    #[test]
    fn zoom_at_pointer_keeps_point_under_pointer() {
        let mut v = view();
        let at = (900.0, 250.0);
        let p = v.plane_point(at, WIN);
        let s0 = v.to_screen(p, WIN).unwrap();
        v.zoom_at(0.6, at, WIN);
        assert!((v.dist - 5.4).abs() < 1e-4);
        let s1 = v.to_screen(p, WIN).unwrap();
        assert!((s0.0 - s1.0).abs() < 1e-2 && (s0.1 - s1.1).abs() < 1e-2);
    }

    #[test]
    fn pan_keeps_point_under_pointer() {
        let mut v = view();
        let p = v.target;
        let s0 = v.to_screen(p, WIN).unwrap();
        v.pan((40.0, -25.0), WIN);
        let s1 = v.to_screen(p, WIN).unwrap();
        assert!((s1.0 - s0.0 - 40.0).abs() < 1e-2 && (s1.1 - s0.1 + 25.0).abs() < 1e-2);
    }

    #[test]
    fn frame_fits_sphere() {
        // Landscape, square and portrait windows.
        for win in [WIN, (800.0, 800.0), (500.0, 900.0)] {
            let mut v = view();
            let (c, r) = (Vec3::new(3.0, 1.0, 2.0), 2.5);
            v.frame(c, r, win);
            let (cx, cy) = (win.0 / 2.0, win.1 / 2.0);
            let (a, b) = (cx * FRAME * MIDDLE, cy * FRAME * MIDDLE);
            // Points all around the sphere land inside the open middle's oval,
            // and the sphere nearly fills it the narrower way.
            let (right, up) = (
                v.to_camera().ray_basis(1.0).0.normalize(),
                v.to_camera().ray_basis(1.0).1.normalize(),
            );
            let mut widest = 0.0f32;
            for i in 0..64 {
                let t = i as f32 / 64.0 * std::f32::consts::TAU;
                let q = c + (right * t.cos() + up * t.sin()) * r;
                let s = v.to_screen(q, win).unwrap();
                let k = ((s.0 - cx) / a).powi(2) + ((s.1 - cy) / b).powi(2);
                assert!(k <= 1.0 + 1e-3, "outside the oval in {win:?}: {k}");
                widest = widest.max(k);
            }
            assert!(
                widest > 0.8,
                "does not fill the middle in {win:?}: {widest}"
            );
            assert!(near(v.target, c, 1e-6));
        }
    }

    #[test]
    fn camera_view_round_trip() {
        let c = Camera {
            pos: Vec3::new(4.0, 2.0, 9.0),
            yaw: -35.0,
            pitch: 12.0,
            fov: 60.0,
        };
        let v = View::from_camera(&c);
        let d = v.to_camera();
        assert!(near(d.pos, c.pos, 1e-4));
        assert_eq!((d.yaw, d.pitch, d.fov), (c.yaw, c.pitch, c.fov));
    }

    #[test]
    fn quick_views_angles() {
        let mut v = view();
        let (t, d) = (v.target, v.dist);
        v.quick(Quick::Front);
        assert_eq!((v.yaw, v.pitch), (0.0, 0.0));
        v.quick(Quick::Side);
        assert_eq!((v.yaw, v.pitch), (90.0, 0.0));
        v.quick(Quick::Top);
        assert_eq!(v.pitch, -89.0);
        assert_eq!((v.target, v.dist), (t, d));
    }

    #[test]
    fn frame_guide_inside_oval() {
        for win in [(1200.0, 800.0), (800.0, 800.0), (500.0, 900.0)] {
            for aspect in [16.0 / 9.0, 1.0, 0.5] {
                let (x, y, w, h) = render_frame_guide(win, aspect);
                assert!((w / h - aspect).abs() < 1e-3);
                let (cx, cy) = (win.0 / 2.0, win.1 / 2.0);
                let (a, b) = (cx * FRAME, cy * FRAME);
                for (px, py) in [(x, y), (x + w, y), (x, y + h), (x + w, y + h)] {
                    let k = ((px - cx) / a).powi(2) + ((py - cy) / b).powi(2);
                    assert!(k <= 1.0, "corner outside oval: {k}");
                }
                assert!(((x + w / 2.0) - cx).abs() < 1e-3 && ((y + h / 2.0) - cy).abs() < 1e-3);
            }
        }
    }
}
