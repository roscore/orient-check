//! Triangle meshes: the raw container and the sanitised "prepared" form used by all analysis.

use crate::math::Vec3;
use std::collections::HashMap;

pub type Tri = [Vec3; 3];

/// Triangles with an area at or below this (mm^2) are treated as degenerate and dropped.
pub const MIN_TRI_AREA: f64 = 1e-12;

/// A bag of triangles in millimetres, counter-clockwise seen from outside (as far as the file says).
#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub tris: Vec<Tri>,
}

impl Mesh {
    pub fn new(tris: Vec<Tri>) -> Mesh {
        Mesh { tris }
    }
    pub fn len(&self) -> usize {
        self.tris.len()
    }
    pub fn is_empty(&self) -> bool {
        self.tris.is_empty()
    }
    pub fn append(&mut self, other: &Mesh) {
        self.tris.extend_from_slice(&other.tris);
    }
    /// Apply a point transform; `mirror` reverses the winding (needed for negative-determinant transforms).
    pub fn mapped(&self, f: impl Fn(Vec3) -> Vec3, mirror: bool) -> Mesh {
        let tris = self
            .tris
            .iter()
            .map(|t| {
                let (a, b, c) = (f(t[0]), f(t[1]), f(t[2]));
                if mirror {
                    [a, c, b]
                } else {
                    [a, b, c]
                }
            })
            .collect();
        Mesh { tris }
    }
    pub fn translated(&self, d: Vec3) -> Mesh {
        self.mapped(|p| p + d, false)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub min: Vec3,
    pub max: Vec3,
}

impl Bounds {
    pub fn empty() -> Bounds {
        Bounds {
            min: Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY),
            max: Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY),
        }
    }
    pub fn grow(&mut self, p: Vec3) {
        self.min = self.min.min(p);
        self.max = self.max.max(p);
    }
    pub fn is_valid(&self) -> bool {
        self.min.x <= self.max.x && self.min.y <= self.max.y && self.min.z <= self.max.z
    }
    pub fn size(&self) -> Vec3 {
        if self.is_valid() {
            self.max - self.min
        } else {
            Vec3::ZERO
        }
    }
    pub fn center(&self) -> Vec3 {
        if self.is_valid() {
            (self.min + self.max) * 0.5
        } else {
            Vec3::ZERO
        }
    }
    pub fn diag(&self) -> f64 {
        self.size().len()
    }
}

/// A sanitised mesh plus everything the analysis needs repeatedly.
#[derive(Clone, Debug)]
pub struct Prepared {
    pub tris: Vec<Tri>,
    /// Unit outward normals (from the winding).
    pub normals: Vec<Vec3>,
    pub areas: Vec<f64>,
    pub bounds: Bounds,
    pub surface_area: f64,
    /// Absolute volume in mm^3 (signed tetrahedra sum). Only trustworthy when `closed`.
    pub volume: f64,
    /// Volume centroid when the mesh is closed, otherwise the area-weighted centroid.
    pub centroid: Vec3,
    /// Every edge is shared by exactly two triangles with opposite directions.
    pub closed: bool,
    /// The winding was inverted (negative volume) and has been flipped.
    pub flipped: bool,
    pub source_tris: usize,
    /// Non-finite or zero-area triangles that were removed.
    pub dropped: usize,
}

impl Prepared {
    pub fn empty() -> Prepared {
        Prepared {
            tris: Vec::new(),
            normals: Vec::new(),
            areas: Vec::new(),
            bounds: Bounds { min: Vec3::ZERO, max: Vec3::ZERO },
            surface_area: 0.0,
            volume: 0.0,
            centroid: Vec3::ZERO,
            closed: false,
            flipped: false,
            source_tris: 0,
            dropped: 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.tris.is_empty()
    }

    pub fn new(mesh: &Mesh) -> Prepared {
        let mut tris: Vec<Tri> = Vec::with_capacity(mesh.tris.len());
        let mut normals: Vec<Vec3> = Vec::with_capacity(mesh.tris.len());
        let mut areas: Vec<f64> = Vec::with_capacity(mesh.tris.len());
        let mut bounds = Bounds::empty();
        let mut surface = 0.0;
        for t in &mesh.tris {
            if !(t[0].is_finite() && t[1].is_finite() && t[2].is_finite()) {
                continue;
            }
            let c = (t[1] - t[0]).cross(t[2] - t[0]);
            let l = c.len();
            let area = l * 0.5;
            if !area.is_finite() || area <= MIN_TRI_AREA {
                continue;
            }
            tris.push(*t);
            normals.push(c / l);
            areas.push(area);
            surface += area;
            bounds.grow(t[0]);
            bounds.grow(t[1]);
            bounds.grow(t[2]);
        }
        let source_tris = mesh.tris.len();
        let dropped = source_tris - tris.len();
        if tris.is_empty() || !surface.is_finite() {
            return Prepared { source_tris, dropped, ..Prepared::empty() };
        }

        let closed = is_closed(&tris, bounds.diag());
        let o = bounds.center();
        let mut vol6 = 0.0;
        let mut csum = Vec3::ZERO;
        for t in &tris {
            let (a, b, c) = (t[0] - o, t[1] - o, t[2] - o);
            let v = a.dot(b.cross(c));
            vol6 += v;
            csum += (a + b + c) * v;
        }
        let mut flipped = false;
        if closed && vol6 < 0.0 {
            for t in tris.iter_mut() {
                t.swap(1, 2);
            }
            for n in normals.iter_mut() {
                *n = -*n;
            }
            vol6 = -vol6;
            csum = -csum;
            flipped = true;
        }
        let volume = vol6.abs() / 6.0;
        let centroid = if closed && volume > 1e-9 && vol6.abs() > 0.0 {
            o + csum / (4.0 * vol6)
        } else {
            let mut s = Vec3::ZERO;
            for (t, a) in tris.iter().zip(&areas) {
                s += (t[0] + t[1] + t[2]) * (*a / 3.0);
            }
            s / surface
        };
        let centroid = if centroid.is_finite() { centroid } else { o };

        Prepared {
            tris,
            normals,
            areas,
            bounds,
            surface_area: surface,
            volume: if volume.is_finite() { volume } else { 0.0 },
            centroid,
            closed,
            flipped,
            source_tris,
            dropped,
        }
    }

    /// A lighter stand-in for very large meshes: the largest triangles are kept as they are and the
    /// rest is stride-sampled with scaled areas, so that area sums stay unbiased. Totals such as
    /// volume, centroid and bounds are those of the full mesh.
    pub fn reduced(&self, target: usize) -> Prepared {
        let n = self.tris.len();
        if n <= target || target < 8 {
            return self.clone();
        }
        let keep_big = target / 2;
        let mut order: Vec<u32> = (0..n as u32).collect();
        order.select_nth_unstable_by(keep_big, |&a, &b| self.areas[b as usize].total_cmp(&self.areas[a as usize]));
        let (big, rest) = order.split_at_mut(keep_big);
        big.sort_unstable();
        rest.sort_unstable();
        let want = target - keep_big;
        let stride = (rest.len() + want - 1) / want.max(1);
        let rest_area: f64 = rest.iter().map(|&i| self.areas[i as usize]).sum();
        let picked: Vec<u32> = rest.iter().step_by(stride.max(1)).copied().collect();
        let picked_area: f64 = picked.iter().map(|&i| self.areas[i as usize]).sum();
        let scale = if picked_area > 0.0 { rest_area / picked_area } else { 1.0 };

        let mut tris = Vec::with_capacity(big.len() + picked.len());
        let mut normals = Vec::with_capacity(tris.capacity());
        let mut areas = Vec::with_capacity(tris.capacity());
        for &i in big.iter() {
            tris.push(self.tris[i as usize]);
            normals.push(self.normals[i as usize]);
            areas.push(self.areas[i as usize]);
        }
        for &i in &picked {
            tris.push(self.tris[i as usize]);
            normals.push(self.normals[i as usize]);
            areas.push(self.areas[i as usize] * scale);
        }
        Prepared { tris, normals, areas, ..self.clone_header() }
    }

    fn clone_header(&self) -> Prepared {
        Prepared {
            tris: Vec::new(),
            normals: Vec::new(),
            areas: Vec::new(),
            bounds: self.bounds,
            surface_area: self.surface_area,
            volume: self.volume,
            centroid: self.centroid,
            closed: self.closed,
            flipped: self.flipped,
            source_tris: self.source_tris,
            dropped: self.dropped,
        }
    }

    /// Nearest intersection of a ray (model space) with the mesh, both faces. Returns (triangle, distance).
    pub fn raycast(&self, origin: Vec3, dir: Vec3) -> Option<(usize, f64)> {
        let mut best: Option<(usize, f64)> = None;
        for (i, t) in self.tris.iter().enumerate() {
            let e1 = t[1] - t[0];
            let e2 = t[2] - t[0];
            let p = dir.cross(e2);
            let det = e1.dot(p);
            if det.abs() < 1e-14 {
                continue;
            }
            let inv = 1.0 / det;
            let tv = origin - t[0];
            let u = tv.dot(p) * inv;
            if !(0.0..=1.0).contains(&u) {
                continue;
            }
            let q = tv.cross(e1);
            let v = dir.dot(q) * inv;
            if v < 0.0 || u + v > 1.0 {
                continue;
            }
            let d = e2.dot(q) * inv;
            if d > 1e-9 && best.map_or(true, |(_, bd)| d < bd) {
                best = Some((i, d));
            }
        }
        best
    }
}

/// True when the welded mesh is a closed, consistently oriented surface.
fn is_closed(tris: &[Tri], diag: f64) -> bool {
    if tris.is_empty() {
        return false;
    }
    let q = (diag * 1e-6).max(1e-9);
    let inv = 1.0 / q;
    let mut map: HashMap<(i64, i64, i64), u32> = HashMap::with_capacity(tris.len() / 2 + 16);
    let mut keys: Vec<u64> = Vec::with_capacity(tris.len() * 3);
    for t in tris {
        let mut id = [0u32; 3];
        for k in 0..3 {
            let p = t[k];
            let key = ((p.x * inv).round() as i64, (p.y * inv).round() as i64, (p.z * inv).round() as i64);
            let next = map.len() as u32;
            id[k] = *map.entry(key).or_insert(next);
        }
        for k in 0..3 {
            let (i, j) = (id[k], id[(k + 1) % 3]);
            if i == j {
                return false;
            }
            let (lo, hi, dir) = if i < j { (i, j, 0u64) } else { (j, i, 1u64) };
            keys.push(((lo as u64) << 33) | ((hi as u64) << 1) | dir);
        }
    }
    keys.sort_unstable();
    let mut i = 0;
    while i < keys.len() {
        let e = keys[i] >> 1;
        let mut j = i;
        while j < keys.len() && keys[j] >> 1 == e {
            j += 1;
        }
        if j - i != 2 || (keys[i] & 1) == (keys[i + 1] & 1) {
            return false;
        }
        i = j;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::samples;

    #[test]
    fn cube_is_closed_with_exact_volume_and_centroid() {
        let p = Prepared::new(&samples::cuboid(Vec3::new(1.0, 2.0, 3.0), Vec3::new(11.0, 12.0, 13.0)));
        assert!(p.closed);
        assert!(!p.flipped);
        assert_eq!(p.tris.len(), 12);
        assert!((p.volume - 1000.0).abs() < 1e-6);
        assert!((p.surface_area - 600.0).abs() < 1e-6);
        assert!((p.centroid - Vec3::new(6.0, 7.0, 8.0)).len() < 1e-9);
        for (n, t) in p.normals.iter().zip(&p.tris) {
            // outward: pointing away from the centre
            let c = (t[0] + t[1] + t[2]) / 3.0 - Vec3::new(6.0, 7.0, 8.0);
            assert!(n.dot(c) > 0.0);
        }
    }

    #[test]
    fn inverted_winding_is_flipped_and_open_meshes_are_detected() {
        let cube = samples::cuboid(Vec3::ZERO, Vec3::new(2.0, 2.0, 2.0));
        let inverted = cube.mapped(|p| p, true);
        let p = Prepared::new(&inverted);
        assert!(p.closed && p.flipped);
        assert!((p.volume - 8.0).abs() < 1e-9);
        assert!(p.normals.iter().zip(&p.tris).all(|(n, t)| n.dot((t[0] + t[1] + t[2]) / 3.0 - Vec3::new(1.0, 1.0, 1.0)) > 0.0));

        let mut open = cube.clone();
        open.tris.pop();
        let q = Prepared::new(&open);
        assert!(!q.closed);
        assert!(q.centroid.is_finite());
    }

    #[test]
    fn degenerate_triangles_are_dropped_and_empty_is_safe() {
        let mut m = samples::cuboid(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0));
        m.tris.push([Vec3::ZERO, Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)]);
        m.tris.push([Vec3::new(f64::NAN, 0.0, 0.0), Vec3::X, Vec3::Y]);
        m.tris.push([Vec3::new(f64::INFINITY, 0.0, 0.0), Vec3::X, Vec3::Y]);
        let p = Prepared::new(&m);
        assert_eq!(p.dropped, 3);
        assert_eq!(p.tris.len(), 12);
        assert!(p.closed);
        let e = Prepared::new(&Mesh::default());
        assert!(e.is_empty() && e.volume == 0.0 && e.centroid.is_finite());
        assert!(e.raycast(Vec3::ZERO, Vec3::Z).is_none());
    }

    #[test]
    fn reduced_keeps_area_and_picks_the_front_face() {
        // a finely tessellated plate: 40x40 grid of squares = 3200 triangles
        let mut tris = Vec::new();
        for i in 0..40 {
            for j in 0..40 {
                let (x0, y0, x1, y1) = (i as f64, j as f64, i as f64 + 1.0, j as f64 + 1.0);
                tris.push([Vec3::new(x0, y0, 0.0), Vec3::new(x1, y0, 0.0), Vec3::new(x1, y1, 0.0)]);
                tris.push([Vec3::new(x0, y0, 0.0), Vec3::new(x1, y1, 0.0), Vec3::new(x0, y1, 0.0)]);
            }
        }
        let p = Prepared::new(&Mesh::new(tris));
        let r = p.reduced(400);
        assert!(r.tris.len() <= 420 && r.tris.len() >= 300);
        let total: f64 = r.areas.iter().sum();
        assert!((total - 1600.0).abs() < 1e-6, "reduced area {total}");
        let hit = p.raycast(Vec3::new(10.25, 20.25, 5.0), Vec3::new(0.0, 0.0, -1.0)).unwrap();
        assert!((hit.1 - 5.0).abs() < 1e-9);
    }
}
