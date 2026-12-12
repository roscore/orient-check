//! Small, dependency-free linear algebra and 2D geometry helpers (all f64).

use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub};

/// 3D vector.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    pub const ZERO: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
    pub const X: Vec3 = Vec3 { x: 1.0, y: 0.0, z: 0.0 };
    pub const Y: Vec3 = Vec3 { x: 0.0, y: 1.0, z: 0.0 };
    pub const Z: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 1.0 };

    #[inline]
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Vec3 { x, y, z }
    }
    #[inline]
    pub fn dot(self, o: Vec3) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    #[inline]
    pub fn cross(self, o: Vec3) -> Vec3 {
        Vec3::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }
    #[inline]
    pub fn len2(self) -> f64 {
        self.dot(self)
    }
    #[inline]
    pub fn len(self) -> f64 {
        self.len2().sqrt()
    }
    /// Unit vector, or None for zero / non-finite input.
    pub fn normalized(self) -> Option<Vec3> {
        let l = self.len();
        if l.is_finite() && l > 1e-300 {
            Some(self / l)
        } else {
            None
        }
    }
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
    pub fn min(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x.min(o.x), self.y.min(o.y), self.z.min(o.z))
    }
    pub fn max(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x.max(o.x), self.y.max(o.y), self.z.max(o.z))
    }
    /// Angle between two vectors in radians (0 for degenerate input).
    pub fn angle_to(self, o: Vec3) -> f64 {
        let a = self.cross(o).len().atan2(self.dot(o));
        if a.is_finite() {
            a
        } else {
            0.0
        }
    }
}

impl Add for Vec3 {
    type Output = Vec3;
    #[inline]
    fn add(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}
impl AddAssign for Vec3 {
    #[inline]
    fn add_assign(&mut self, o: Vec3) {
        *self = *self + o;
    }
}
impl Sub for Vec3 {
    type Output = Vec3;
    #[inline]
    fn sub(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}
impl Mul<f64> for Vec3 {
    type Output = Vec3;
    #[inline]
    fn mul(self, s: f64) -> Vec3 {
        Vec3::new(self.x * s, self.y * s, self.z * s)
    }
}
impl Mul<Vec3> for f64 {
    type Output = Vec3;
    #[inline]
    fn mul(self, v: Vec3) -> Vec3 {
        v * self
    }
}
impl Div<f64> for Vec3 {
    type Output = Vec3;
    #[inline]
    fn div(self, s: f64) -> Vec3 {
        Vec3::new(self.x / s, self.y / s, self.z / s)
    }
}
impl Neg for Vec3 {
    type Output = Vec3;
    #[inline]
    fn neg(self) -> Vec3 {
        Vec3::new(-self.x, -self.y, -self.z)
    }
}

/// 3x3 matrix stored as rows. For an orientation, row 0/1 are the world X/Y axes and
/// row 2 is the world "up" axis, all expressed in model coordinates, so that
/// `world = rot * model` and `world.z = rot.r[2] . model`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat3 {
    pub r: [Vec3; 3],
}

impl Mat3 {
    pub const IDENTITY: Mat3 = Mat3 { r: [Vec3::X, Vec3::Y, Vec3::Z] };

    pub fn mul_vec(&self, v: Vec3) -> Vec3 {
        Vec3::new(self.r[0].dot(v), self.r[1].dot(v), self.r[2].dot(v))
    }

    /// Matrix product `self * o`.
    pub fn mul_mat(&self, o: &Mat3) -> Mat3 {
        let row = |i: usize| self.r[i].x * o.r[0] + self.r[i].y * o.r[1] + self.r[i].z * o.r[2];
        Mat3 { r: [row(0), row(1), row(2)] }
    }

    pub fn transpose(&self) -> Mat3 {
        let c = |j: usize| {
            let g = |v: Vec3| match j {
                0 => v.x,
                1 => v.y,
                _ => v.z,
            };
            Vec3::new(g(self.r[0]), g(self.r[1]), g(self.r[2]))
        };
        Mat3 { r: [c(0), c(1), c(2)] }
    }

    pub fn det(&self) -> f64 {
        self.r[0].dot(self.r[1].cross(self.r[2]))
    }

    /// Rotation of `angle` radians about a (not necessarily unit) axis (Rodrigues).
    pub fn axis_angle(axis: Vec3, angle: f64) -> Mat3 {
        let k = match axis.normalized() {
            Some(k) => k,
            None => return Mat3::IDENTITY,
        };
        let (s, c) = angle.sin_cos();
        let t = 1.0 - c;
        Mat3 {
            r: [
                Vec3::new(t * k.x * k.x + c, t * k.x * k.y - s * k.z, t * k.x * k.z + s * k.y),
                Vec3::new(t * k.x * k.y + s * k.z, t * k.y * k.y + c, t * k.y * k.z - s * k.x),
                Vec3::new(t * k.x * k.z - s * k.y, t * k.y * k.z + s * k.x, t * k.z * k.z + c),
            ],
        }
    }

    pub fn rot_x(deg: f64) -> Mat3 {
        Mat3::axis_angle(Vec3::X, deg.to_radians())
    }
    pub fn rot_y(deg: f64) -> Mat3 {
        Mat3::axis_angle(Vec3::Y, deg.to_radians())
    }
    pub fn rot_z(deg: f64) -> Mat3 {
        Mat3::axis_angle(Vec3::Z, deg.to_radians())
    }

    /// Re-orthonormalise the rows (Gram-Schmidt) to stop drift after many composed rotations.
    pub fn orthonormalized(&self) -> Mat3 {
        let r0 = self.r[0].normalized().unwrap_or(Vec3::X);
        let r1 = (self.r[1] - r0 * r0.dot(self.r[1])).normalized().unwrap_or(Vec3::Y);
        let r2 = r0.cross(r1);
        Mat3 { r: [r0, r1, r2] }
    }
}

/// Minimal rotation that maps unit-direction `from` onto `to`.
pub fn rotation_taking(from: Vec3, to: Vec3) -> Mat3 {
    let (f, t) = match (from.normalized(), to.normalized()) {
        (Some(f), Some(t)) => (f, t),
        _ => return Mat3::IDENTITY,
    };
    let c = f.dot(t);
    if c > 1.0 - 1e-12 {
        return Mat3::IDENTITY;
    }
    if c < -1.0 + 1e-12 {
        // antiparallel: half-turn about any axis perpendicular to f
        let mut axis = f.cross(Vec3::X);
        if axis.len2() < 1e-6 {
            axis = f.cross(Vec3::Y);
        }
        return Mat3::axis_angle(axis, std::f64::consts::PI);
    }
    let axis = f.cross(t);
    let angle = axis.len().atan2(c);
    Mat3::axis_angle(axis, angle)
}

/// Rotation that makes the model-space direction `d` point straight down (-Z) in the world.
/// The face with outward normal `d` then rests on the bed.
pub fn down_rotation(d: Vec3) -> Mat3 {
    rotation_taking(d, Vec3::new(0.0, 0.0, -1.0))
}

// ---------------------------------------------------------------------------------------------
// 2D geometry
// ---------------------------------------------------------------------------------------------

pub type P2 = [f64; 2];

#[inline]
fn cross2(o: P2, a: P2, b: P2) -> f64 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

/// Convex hull (Andrew's monotone chain), counter-clockwise, without collinear points and
/// without repeating the first point. Non-finite points are ignored. Fewer than 3 distinct
/// points are returned as they are (0, 1 or 2 points).
pub fn convex_hull(mut pts: Vec<P2>) -> Vec<P2> {
    pts.retain(|p| p[0].is_finite() && p[1].is_finite());
    pts.sort_unstable_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    pts.dedup_by(|a, b| a[0] == b[0] && a[1] == b[1]);
    if pts.len() < 3 {
        return pts;
    }
    let mut lower: Vec<P2> = Vec::with_capacity(pts.len().min(64));
    for &p in &pts {
        while lower.len() >= 2 && cross2(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0.0 {
            lower.pop();
        }
        lower.push(p);
    }
    let mut upper: Vec<P2> = Vec::with_capacity(pts.len().min(64));
    for &p in pts.iter().rev() {
        while upper.len() >= 2 && cross2(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0.0 {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// Area of a simple polygon (shoelace), always >= 0.
pub fn polygon_area(poly: &[P2]) -> f64 {
    if poly.len() < 3 {
        return 0.0;
    }
    let mut s = 0.0;
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        s += a[0] * b[1] - b[0] * a[1];
    }
    (s * 0.5).abs()
}

/// Minimum width of a convex polygon (counter-clockwise, as returned by [`convex_hull`])
/// using rotating calipers. Polygons with fewer than 3 vertices have width 0.
pub fn min_width(h: &[P2]) -> f64 {
    let n = h.len();
    if n < 3 {
        return 0.0;
    }
    let mut best = f64::INFINITY;
    let mut j = 1usize;
    for i in 0..n {
        let a = h[i];
        let b = h[(i + 1) % n];
        let e = [b[0] - a[0], b[1] - a[1]];
        let len = (e[0] * e[0] + e[1] * e[1]).sqrt();
        if len <= 0.0 {
            continue;
        }
        if j < i + 1 {
            j = i + 1;
        }
        let dist = |k: usize| {
            let p = h[k % n];
            (e[0] * (p[1] - a[1]) - e[1] * (p[0] - a[0])).abs()
        };
        // advance the antipodal pointer while the next vertex is farther from the edge line
        let mut guard = 0;
        while dist(j + 1) > dist(j) + 1e-12 && guard < 2 * n {
            j += 1;
            guard += 1;
        }
        best = best.min(dist(j) / len);
    }
    if best.is_finite() {
        best
    } else {
        0.0
    }
}

fn dist_point_segment(p: P2, a: P2, b: P2) -> f64 {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let ap = [p[0] - a[0], p[1] - a[1]];
    let l2 = ab[0] * ab[0] + ab[1] * ab[1];
    let t = if l2 > 0.0 { ((ap[0] * ab[0] + ap[1] * ab[1]) / l2).clamp(0.0, 1.0) } else { 0.0 };
    let q = [a[0] + ab[0] * t, a[1] + ab[1] * t];
    ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt()
}

/// Distance from `p` to the boundary of the convex polygon (0 when inside). Works for hulls of 1 or 2 points.
pub fn dist_to_hull(h: &[P2], p: P2) -> f64 {
    match h.len() {
        0 => f64::INFINITY,
        1 => dist_point_segment(p, h[0], h[0]),
        2 => dist_point_segment(p, h[0], h[1]),
        n => {
            let mut inside = true;
            let mut best = f64::INFINITY;
            for i in 0..n {
                let a = h[i];
                let b = h[(i + 1) % n];
                if cross2(a, b, p) < 0.0 {
                    inside = false;
                }
                best = best.min(dist_point_segment(p, a, b));
            }
            if inside {
                0.0
            } else {
                best
            }
        }
    }
}

/// Point-in-convex-polygon test with a tolerance (`eps` in length units).
pub fn point_in_hull(h: &[P2], p: P2, eps: f64) -> bool {
    if h.is_empty() {
        return false;
    }
    dist_to_hull(h, p) <= eps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lcg(seed: &mut u64) -> f64 {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((*seed >> 33) as f64) / ((1u64 << 31) as f64)
    }

    fn brute_min_width(h: &[P2]) -> f64 {
        let n = h.len();
        let mut best = f64::INFINITY;
        for i in 0..n {
            let a = h[i];
            let b = h[(i + 1) % n];
            let e = [b[0] - a[0], b[1] - a[1]];
            let len = (e[0] * e[0] + e[1] * e[1]).sqrt();
            let mut far = 0.0f64;
            for p in h {
                far = far.max((e[0] * (p[1] - a[1]) - e[1] * (p[0] - a[0])).abs() / len);
            }
            best = best.min(far);
        }
        best
    }

    #[test]
    fn calipers_match_bruteforce_on_random_hulls() {
        let mut seed = 12345u64;
        for round in 0..60 {
            let n = 5 + round % 40;
            let pts: Vec<P2> = (0..n)
                .map(|_| [lcg(&mut seed) * 50.0 - 25.0, lcg(&mut seed) * 12.0 - 6.0])
                .collect();
            let h = convex_hull(pts);
            if h.len() < 3 {
                continue;
            }
            let fast = min_width(&h);
            let slow = brute_min_width(&h);
            assert!((fast - slow).abs() < 1e-9, "round {round}: {fast} vs {slow}");
        }
    }

    #[test]
    fn hull_of_rectangle_and_degenerate_sets() {
        let rect = convex_hull(vec![[0.0, 0.0], [3.0, 0.0], [3.0, 60.0], [0.0, 60.0], [1.5, 30.0]]);
        assert_eq!(rect.len(), 4);
        assert!((polygon_area(&rect) - 180.0).abs() < 1e-9);
        assert!((min_width(&rect) - 3.0).abs() < 1e-9);
        assert_eq!(convex_hull(vec![]).len(), 0);
        assert_eq!(convex_hull(vec![[1.0, 1.0], [1.0, 1.0]]).len(), 1);
        assert_eq!(convex_hull(vec![[0.0, 0.0], [1.0, 1.0], [2.0, 2.0]]).len(), 2);
        assert_eq!(min_width(&convex_hull(vec![[0.0, 0.0], [5.0, 0.0]])), 0.0);
        assert_eq!(convex_hull(vec![[f64::NAN, 0.0], [0.0, f64::INFINITY]]).len(), 0);
        assert!(point_in_hull(&rect, [1.0, 1.0], 0.0));
        assert!(!point_in_hull(&rect, [5.0, 1.0], 0.5));
        assert!((dist_to_hull(&rect, [5.0, 1.0]) - 2.0).abs() < 1e-9);
    }

    #[test]
    fn down_rotation_points_the_chosen_direction_down() {
        let dirs = [
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(0.0, 0.0, -1.0),
            Vec3::new(0.3, -0.5, 0.8),
            Vec3::new(-0.7, 0.1, -0.2),
        ];
        for d in dirs {
            let d = d.normalized().unwrap();
            let r = down_rotation(d);
            let down = r.mul_vec(d);
            assert!(down.x.abs() < 1e-9 && down.y.abs() < 1e-9 && (down.z + 1.0).abs() < 1e-9, "{d:?} -> {down:?}");
            assert!((r.det() - 1.0).abs() < 1e-9);
            let rt = r.mul_mat(&r.transpose());
            for i in 0..3 {
                for j in 0..3 {
                    let want = if i == j { 1.0 } else { 0.0 };
                    let got = [rt.r[i].x, rt.r[i].y, rt.r[i].z][j];
                    assert!((got - want).abs() < 1e-9);
                }
            }
        }
    }
}
