//! Orbit camera for the viewer (pure math; f32 column-major matrices for WebGL).
//!
//! World space is Z-up with the print bed at z = 0. The projection centre can be shifted in NDC
//! so that the model sits in the part of the canvas that is not covered by the side panel or the
//! bottom sheet.

use crate::math::{Mat3, Vec3};

pub type M4 = [f32; 16];

pub const MIN_DIST: f64 = 0.05;
pub const MAX_DIST: f64 = 20_000.0;
pub const MAX_PITCH_DEG: f64 = 89.0;
/// Smallest share of the canvas `fit` will still frame the model in.
const MIN_FREE: f64 = 0.2;

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub target: Vec3,
    pub dist: f64,
    /// Rotation about Z in radians (0 looks from +X, positive turns towards +Y).
    pub yaw: f64,
    /// Elevation above the bed plane in radians.
    pub pitch: f64,
    pub fov: f64,
    /// NDC offset of the projection centre, (x, y).
    pub shift: [f64; 2],
    /// Half width and half height of the uncovered part of the canvas, in NDC units (1.0 = all of it).
    pub free: [f64; 2],
}

impl Default for Camera {
    fn default() -> Camera {
        Camera {
            target: Vec3::new(0.0, 0.0, 10.0),
            dist: 120.0,
            yaw: (-50f64).to_radians(),
            pitch: 28f64.to_radians(),
            fov: 38f64.to_radians(),
            shift: [0.0, 0.0],
            free: [1.0, 1.0],
        }
    }
}

impl Camera {
    pub fn eye(&self) -> Vec3 {
        self.target + Vec3::new(self.pitch.cos() * self.yaw.cos(), self.pitch.cos() * self.yaw.sin(), self.pitch.sin()) * self.dist
    }

    /// (right, up, forward) unit vectors of the camera.
    pub fn basis(&self) -> (Vec3, Vec3, Vec3) {
        let fwd = (self.target - self.eye()).normalized().unwrap_or(Vec3::new(0.0, 1.0, 0.0));
        let right = fwd.cross(Vec3::Z).normalized().unwrap_or(Vec3::X);
        let up = right.cross(fwd);
        (right, up, fwd)
    }

    fn near_far(&self) -> (f64, f64) {
        ((self.dist * 0.02).max(0.01), self.dist * 40.0 + 10.0)
    }

    pub fn view(&self) -> M4 {
        let eye = self.eye();
        let (r, u, f) = self.basis();
        let mut m = [0.0f32; 16];
        m[0] = r.x as f32;
        m[4] = r.y as f32;
        m[8] = r.z as f32;
        m[12] = -r.dot(eye) as f32;
        m[1] = u.x as f32;
        m[5] = u.y as f32;
        m[9] = u.z as f32;
        m[13] = -u.dot(eye) as f32;
        m[2] = -f.x as f32;
        m[6] = -f.y as f32;
        m[10] = -f.z as f32;
        m[14] = f.dot(eye) as f32;
        m[15] = 1.0;
        m
    }

    pub fn proj(&self, aspect: f64) -> M4 {
        let f = 1.0 / (self.fov * 0.5).tan();
        let (n, fa) = self.near_far();
        let mut m = [0.0f32; 16];
        m[0] = (f / aspect.max(1e-6)) as f32;
        m[5] = f as f32;
        m[8] = -self.shift[0] as f32;
        m[9] = -self.shift[1] as f32;
        m[10] = ((fa + n) / (n - fa)) as f32;
        m[11] = -1.0;
        m[14] = (2.0 * fa * n / (n - fa)) as f32;
        m
    }

    pub fn view_proj(&self, aspect: f64) -> M4 {
        mul(&self.proj(aspect), &self.view())
    }

    /// World point to NDC (x, y), or None when it is behind the camera.
    pub fn project(&self, p: Vec3, aspect: f64) -> Option<[f64; 2]> {
        let (r, u, f) = self.basis();
        let d = p - self.eye();
        let depth = d.dot(f);
        if depth <= 1e-9 {
            return None;
        }
        let k = 1.0 / (self.fov * 0.5).tan();
        Some([k / aspect * d.dot(r) / depth + self.shift[0], k * d.dot(u) / depth + self.shift[1]])
    }

    /// World-space ray through an NDC point (origin, unit direction).
    pub fn ray(&self, nx: f64, ny: f64, aspect: f64) -> (Vec3, Vec3) {
        let (r, u, f) = self.basis();
        let th = (self.fov * 0.5).tan();
        let dir = r * ((nx - self.shift[0]) * aspect * th) + u * ((ny - self.shift[1]) * th) + f;
        (self.eye(), dir.normalized().unwrap_or(f))
    }

    /// Drag by (dx, dy) pixels.
    pub fn orbit(&mut self, dx: f64, dy: f64) {
        self.yaw -= dx * 0.0075;
        let lim = MAX_PITCH_DEG.to_radians();
        self.pitch = (self.pitch + dy * 0.0075).clamp(-lim, lim);
    }

    /// Pan by (dx, dy) pixels in a viewport that is `view_h` pixels tall.
    pub fn pan(&mut self, dx: f64, dy: f64, view_h: f64) {
        let (r, u, _) = self.basis();
        let per_px = 2.0 * self.dist * (self.fov * 0.5).tan() / view_h.max(1.0);
        self.target = self.target - r * (dx * per_px) + u * (dy * per_px);
    }

    pub fn zoom(&mut self, factor: f64) {
        if factor.is_finite() && factor > 0.0 {
            self.dist = (self.dist * factor).clamp(MIN_DIST, MAX_DIST);
        }
    }

    /// Tell the camera which part of a `cw` x `ch` canvas is covered by the side panel, the top bar
    /// and the bottom sheet (lengths in the unit of the canvas size). The projection centre moves to the
    /// middle of what is left and `fit` frames the model inside it.
    pub fn set_insets(&mut self, cw: f64, ch: f64, left: f64, top: f64, right: f64, bottom: f64) {
        let (cw, ch) = (cw.max(1.0), ch.max(1.0));
        self.shift = [(left - right) / cw, (bottom - top) / ch];
        self.free = [((cw - left - right) / cw).clamp(MIN_FREE, 1.0), ((ch - top - bottom) / ch).clamp(MIN_FREE, 1.0)];
    }

    /// Frame a part whose rotated bounding box measures `size` and which stands on the bed
    /// centred on the origin, inside the uncovered part of the canvas.
    pub fn fit(&mut self, size: Vec3, aspect: f64) {
        let radius = (0.5 * size.len()).max(1e-3);
        self.target = Vec3::new(0.0, 0.0, size.z * 0.5);
        let th = (self.fov * 0.5).tan();
        let hw = self.free[0].clamp(MIN_FREE, 1.0);
        let hh = self.free[1].clamp(MIN_FREE, 1.0);
        let k = (hh * th).min(hw * aspect.max(0.1) * th);
        let sin_a = k / (1.0 + k * k).sqrt();
        self.dist = (radius / sin_a * 1.12).clamp(MIN_DIST, MAX_DIST);
    }
}

/// Column-major product a * b.
pub fn mul(a: &M4, b: &M4) -> M4 {
    let mut o = [0.0f32; 16];
    for c in 0..4 {
        for r in 0..4 {
            let mut s = 0.0f32;
            for k in 0..4 {
                s += a[k * 4 + r] * b[c * 4 + k];
            }
            o[c * 4 + r] = s;
        }
    }
    o
}

/// Model matrix: rotate by `rot` (model to world), then lift by `lift` along Z.
pub fn model_matrix(rot: &Mat3, lift: f64) -> M4 {
    let mut m = [0.0f32; 16];
    for i in 0..3 {
        let row = rot.r[i];
        m[i] = row.x as f32;
        m[4 + i] = row.y as f32;
        m[8 + i] = row.z as f32;
    }
    m[14] = lift as f32;
    m[15] = 1.0;
    m
}

/// The rotation as a column-major 3x3 (for transforming normals).
pub fn rot3(rot: &Mat3) -> [f32; 9] {
    let mut m = [0.0f32; 9];
    for i in 0..3 {
        let row = rot.r[i];
        m[i] = row.x as f32;
        m[3 + i] = row.y as f32;
        m[6 + i] = row.z as f32;
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cam() -> Camera {
        let mut c = Camera::default();
        c.target = Vec3::new(3.0, -2.0, 7.0);
        c.dist = 90.0;
        c.yaw = 0.7;
        c.pitch = 0.5;
        c
    }

    #[test]
    fn target_projects_to_the_shifted_centre_and_matrices_agree() {
        let mut c = cam();
        c.shift = [-0.3, 0.12];
        let a = 1.6;
        let p = c.project(c.target, a).unwrap();
        assert!((p[0] + 0.3).abs() < 1e-9 && (p[1] - 0.12).abs() < 1e-9, "{p:?}");
        // the f32 matrix gives the same answer
        let m = c.view_proj(a);
        for q in [c.target, Vec3::new(10.0, 4.0, 0.0), Vec3::new(-8.0, 1.0, 25.0)] {
            let clip = [
                m[0] * q.x as f32 + m[4] * q.y as f32 + m[8] * q.z as f32 + m[12],
                m[1] * q.x as f32 + m[5] * q.y as f32 + m[9] * q.z as f32 + m[13],
                m[3] * q.x as f32 + m[7] * q.y as f32 + m[11] * q.z as f32 + m[15],
            ];
            let want = c.project(q, a).unwrap();
            assert!(((clip[0] / clip[2]) as f64 - want[0]).abs() < 2e-4, "{} vs {}", clip[0] / clip[2], want[0]);
            assert!(((clip[1] / clip[2]) as f64 - want[1]).abs() < 2e-4);
        }
        // behind the camera
        assert!(c.project(c.eye() - c.basis().2 * 5.0, a).is_none());
    }

    #[test]
    fn a_ray_through_a_projected_point_passes_through_it() {
        let mut c = cam();
        c.shift = [0.0, 0.25];
        let a = 0.75;
        for q in [Vec3::new(1.0, 2.0, 3.0), Vec3::new(-20.0, 15.0, 0.0), Vec3::new(5.0, -9.0, 40.0)] {
            let n = c.project(q, a).unwrap();
            let (o, d) = c.ray(n[0], n[1], a);
            let t = (q - o).dot(d);
            let miss = (o + d * t - q).len();
            assert!(miss < 1e-6, "ray misses by {miss}");
            assert!(t > 0.0);
        }
    }

    #[test]
    fn orbit_pan_zoom_stay_in_bounds_and_move_the_right_way() {
        let mut c = Camera::default();
        c.orbit(0.0, 1.0e6);
        assert!((c.pitch - 89f64.to_radians()).abs() < 1e-12);
        c.orbit(0.0, -1.0e7);
        assert!((c.pitch + 89f64.to_radians()).abs() < 1e-12);
        let (r0, _, _) = c.basis();
        assert!(r0.is_finite());
        let mut c = Camera::default();
        let yaw0 = c.yaw;
        c.orbit(100.0, 0.0);
        assert!(c.yaw < yaw0, "dragging right turns the camera to the left");
        c.zoom(1e-9);
        assert_eq!(c.dist, MIN_DIST);
        c.zoom(1e12);
        assert_eq!(c.dist, MAX_DIST);
        c.zoom(f64::NAN);
        assert_eq!(c.dist, MAX_DIST);
        // dragging right pans the scene to the right: the target moves to the camera's left
        let mut c = Camera::default();
        let before = c.project(Vec3::ZERO, 1.0).unwrap()[0];
        c.pan(50.0, 0.0, 800.0);
        let after = c.project(Vec3::ZERO, 1.0).unwrap()[0];
        assert!(after > before, "{before} -> {after}");
    }

    #[test]
    fn fit_keeps_the_box_inside_the_free_area() {
        // (canvas w, h, left, top, right, bottom): empty, desktop panel, phone with sheet and top bar, panel only
        let layouts = [
            (1000.0, 560.0, 0.0, 0.0, 0.0, 0.0, 1.78),
            (1280.0, 720.0, 0.0, 70.0, 360.0, 0.0, 1.78),
            (390.0, 844.0, 0.0, 69.0, 0.0, 557.0, 0.46),
            (390.0, 844.0, 0.0, 69.0, 0.0, 243.0, 0.46),
            (800.0, 640.0, 0.0, 0.0, 400.0, 0.0, 0.9),
        ];
        for (cw, ch, l, t, r, b, aspect) in layouts {
            let mut c = Camera::default();
            c.set_insets(cw, ch, l, t, r, b);
            let shift = c.shift;
            let (hw, hh) = (c.free[0], c.free[1]);
            assert!(hw > 0.0 && hh > 0.0 && hw <= 1.0 && hh <= 1.0);
            let size = Vec3::new(60.0, 40.0, 3.0);
            c.fit(size, aspect);
            for &x in &[-30.0, 30.0] {
                for &y in &[-20.0, 20.0] {
                    for &z in &[0.0, 3.0] {
                        let p = c.project(Vec3::new(x, y, z), aspect).unwrap();
                        assert!((p[0] - shift[0]).abs() <= hw + 1e-9 && (p[1] - shift[1]).abs() <= hh + 1e-9, "{p:?} outside for shift {shift:?}");
                    }
                }
            }
            let tall = Vec3::new(3.0, 3.0, 60.0);
            c.fit(tall, aspect);
            for &z in &[0.0, 60.0] {
                let p = c.project(Vec3::new(1.5, 1.5, z), aspect).unwrap();
                assert!((p[0] - shift[0]).abs() <= hw + 1e-9 && (p[1] - shift[1]).abs() <= hh + 1e-9, "{p:?}");
            }
        }
    }

    #[test]
    fn insets_describe_the_uncovered_rectangle() {
        let mut c = Camera::default();
        // a 400 x 800 canvas: 100 covered at the top, 300 at the bottom, 80 on the right
        c.set_insets(400.0, 800.0, 0.0, 100.0, 80.0, 300.0);
        // the free rectangle is x 0..320, y 100..500 (from the top): its centre is (160, 300)
        assert!((c.shift[0] - (160.0 - 200.0) / 200.0).abs() < 1e-12, "{:?}", c.shift);
        assert!((c.shift[1] - (400.0 - 300.0) / 400.0).abs() < 1e-12, "{:?}", c.shift);
        assert!((c.free[0] - 0.8).abs() < 1e-12 && (c.free[1] - 0.5).abs() < 1e-12, "{:?}", c.free);
        // an absurdly large cover still leaves something to frame
        c.set_insets(400.0, 800.0, 390.0, 0.0, 390.0, 0.0);
        assert!(c.free[0] >= MIN_FREE && c.free[0] <= 1.0);
    }

    #[test]
    fn model_matrix_matches_the_rotation() {
        let rot = Mat3::rot_x(33.0).mul_mat(&Mat3::rot_z(-71.0));
        let m = model_matrix(&rot, 4.5);
        let v = Vec3::new(1.5, -2.0, 0.25);
        let w = rot.mul_vec(v);
        let got = [
            m[0] * v.x as f32 + m[4] * v.y as f32 + m[8] * v.z as f32 + m[12],
            m[1] * v.x as f32 + m[5] * v.y as f32 + m[9] * v.z as f32 + m[13],
            m[2] * v.x as f32 + m[6] * v.y as f32 + m[10] * v.z as f32 + m[14],
        ];
        assert!((got[0] as f64 - w.x).abs() < 1e-5 && (got[1] as f64 - w.y).abs() < 1e-5 && (got[2] as f64 - (w.z + 4.5)).abs() < 1e-5);
        let n = rot3(&rot);
        let gn = [n[0] * v.x as f32 + n[3] * v.y as f32 + n[6] * v.z as f32, n[1] * v.x as f32 + n[4] * v.y as f32 + n[7] * v.z as f32, n[2] * v.x as f32 + n[5] * v.y as f32 + n[8] * v.z as f32];
        assert!((gn[0] as f64 - w.x).abs() < 1e-5 && (gn[2] as f64 - w.z).abs() < 1e-5);
    }
}
