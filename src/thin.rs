//! Thin-wall detection (an approximation).
//!
//! The part is sliced horizontally at up to ~100 heights. In every slice each cross-section segment
//! knows its outward direction (the horizontal part of its triangle's normal). From several sample
//! points per segment a short ray is shot inwards, up to one nozzle width long; if it leaves the
//! solid through another surface within that distance the wall is thinner than the nozzle there and
//! both triangles are flagged. This checks the thickness across the XY plane only: the thickness
//! along the layer direction (a thin flat plate, a thin roof) is not examined, and open or
//! self-intersecting meshes can give false positives or negatives.

use crate::analysis::{ThinSummary, F_THIN};
use crate::math::*;
use crate::mesh::Prepared;

struct Seg {
    a: [f64; 2],
    b: [f64; 2],
    /// Outward unit normal in the slice plane.
    n: [f64; 2],
    tri: u32,
}

/// Visit every grid cell the segment passes through (plus the neighbours, so a coarse sampling is safe).
#[allow(clippy::too_many_arguments)]
fn cells_of(s: &Seg, tag: u32, minx: f64, miny: f64, cell: f64, gw: usize, gh: usize, stamp: &mut [u32], mut f: impl FnMut(usize)) {
    let len = ((s.b[0] - s.a[0]).powi(2) + (s.b[1] - s.a[1]).powi(2)).sqrt();
    let steps = ((len / (0.5 * cell)).ceil() as usize).clamp(1, 100_000);
    for q in 0..=steps {
        let t = q as f64 / steps as f64;
        let x = s.a[0] + (s.b[0] - s.a[0]) * t;
        let y = s.a[1] + (s.b[1] - s.a[1]) * t;
        let cx = ((x - minx) / cell) as isize;
        let cy = ((y - miny) / cell) as isize;
        for dy in -1..=1isize {
            for dx in -1..=1isize {
                let (ix, iy) = (cx + dx, cy + dy);
                if ix < 0 || iy < 0 || ix >= gw as isize || iy >= gh as isize {
                    continue;
                }
                let ci = iy as usize * gw + ix as usize;
                if stamp[ci] == tag {
                    continue;
                }
                stamp[ci] = tag;
                f(ci);
            }
        }
    }
}

/// Run the thin-wall pass for one orientation. `max_levels` bounds the number of slices
/// (the search uses fewer than the interactive view). With `flags` the F_THIN bit is OR-ed in.
pub fn analyze_thin(p: &Prepared, rot: &Mat3, nozzle: f64, max_levels: usize, flags: Option<&mut [u8]>) -> ThinSummary {
    let mut sum = ThinSummary { tris: 0, area_fraction: 0.0, sample_fraction: 0.0, min_thickness: f64::INFINITY, levels: 0 };
    let n = p.tris.len();
    if n == 0 || !(nozzle > 0.0) || !nozzle.is_finite() {
        return sum;
    }
    let (r0, r1, r2) = (rot.r[0], rot.r[1], rot.r[2]);
    let c = p.bounds.center();
    let (mut zmin, mut zmax) = (f64::INFINITY, f64::NEG_INFINITY);
    for t in &p.tris {
        for v in t {
            let z = r2.dot(*v);
            zmin = zmin.min(z);
            zmax = zmax.max(z);
        }
    }
    let height = zmax - zmin;
    if !(height > 1e-9) {
        return sum;
    }
    let levels = ((height / 0.4).ceil() as usize).clamp(8, max_levels.max(8));
    let dz = height / levels as f64;
    sum.levels = levels;

    let mut buckets: Vec<Vec<u32>> = vec![Vec::new(); levels];
    for (i, t) in p.tris.iter().enumerate() {
        if r2.dot(p.normals[i]).abs() > 0.98 {
            continue;
        }
        let z = [r2.dot(t[0]), r2.dot(t[1]), r2.dot(t[2])];
        let lo = z[0].min(z[1]).min(z[2]);
        let hi = z[0].max(z[1]).max(z[2]);
        let kf = ((hi - zmin) / dz - 0.5).floor();
        if kf < 0.0 {
            continue;
        }
        let k0 = (((lo - zmin) / dz) - 0.5).ceil().max(0.0) as usize;
        let k1 = (kf as usize).min(levels - 1);
        for k in k0..=k1 {
            buckets[k].push(i as u32);
        }
    }

    let eps = 1e-4f64.max(nozzle * 1e-3);
    let maxlen = nozzle - eps;
    let mut mark = vec![false; n];
    let (mut total_samples, mut thin_samples) = (0usize, 0usize);
    let mut min_th = f64::INFINITY;

    let mut segs: Vec<Seg> = Vec::new();
    let mut counts: Vec<u32> = Vec::new();
    let mut items: Vec<u32> = Vec::new();
    let mut stamp: Vec<u32> = Vec::new();
    let mut seen: Vec<u32> = Vec::new();

    for (k, bucket) in buckets.iter().enumerate() {
        if bucket.len() < 2 {
            continue;
        }
        let zl = zmin + (k as f64 + 0.5) * dz;
        segs.clear();
        for &ti in bucket {
            let t = &p.tris[ti as usize];
            let nrm = p.normals[ti as usize];
            let (nx, ny) = (r0.dot(nrm), r1.dot(nrm));
            let nl = nx.hypot(ny);
            if nl < 0.2 {
                continue;
            }
            let mut pts = [[0.0f64; 2]; 2];
            let mut np = 0;
            for e in 0..3 {
                let (u, w) = (t[e], t[(e + 1) % 3]);
                let (zu, zw) = (r2.dot(u), r2.dot(w));
                if (zu < zl) != (zw < zl) {
                    let f = (zl - zu) / (zw - zu);
                    let (du, dw) = (u - c, w - c);
                    let (xu, yu) = (r0.dot(du), r1.dot(du));
                    let (xw, yw) = (r0.dot(dw), r1.dot(dw));
                    if np < 2 {
                        pts[np] = [xu + f * (xw - xu), yu + f * (yw - yu)];
                    }
                    np += 1;
                }
            }
            if np == 2 {
                segs.push(Seg { a: pts[0], b: pts[1], n: [nx / nl, ny / nl], tri: ti });
            }
        }
        if segs.len() < 2 {
            continue;
        }

        // uniform grid over the slice
        let (mut minx, mut miny, mut maxx, mut maxy) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for s in &segs {
            for q in [s.a, s.b] {
                minx = minx.min(q[0]);
                miny = miny.min(q[1]);
                maxx = maxx.max(q[0]);
                maxy = maxy.max(q[1]);
            }
        }
        let (w, h) = (maxx - minx, maxy - miny);
        let cell = nozzle.max(w.max(h) / 128.0).max(1e-6);
        let gw = (w / cell) as usize + 1;
        let gh = (h / cell) as usize + 1;
        let ncell = gw * gh;
        stamp.clear();
        stamp.resize(ncell, 0);
        counts.clear();
        counts.resize(ncell + 1, 0);
        let ns = segs.len() as u32;
        for (i, s) in segs.iter().enumerate() {
            cells_of(s, i as u32 + 1, minx, miny, cell, gw, gh, &mut stamp, |ci| counts[ci + 1] += 1);
        }
        for i in 0..ncell {
            counts[i + 1] += counts[i];
        }
        items.clear();
        items.resize(counts[ncell] as usize, 0);
        let mut fill: Vec<u32> = counts[..ncell].to_vec();
        for (i, s) in segs.iter().enumerate() {
            cells_of(s, ns + i as u32 + 1, minx, miny, cell, gw, gh, &mut stamp, |ci| {
                items[fill[ci] as usize] = i as u32;
                fill[ci] += 1;
            });
        }

        seen.clear();
        seen.resize(segs.len(), 0);
        let mut qid = 0u32;
        for si in 0..segs.len() {
            let s = &segs[si];
            let (dx, dy) = (s.b[0] - s.a[0], s.b[1] - s.a[1]);
            let len = dx.hypot(dy);
            if len < 1e-7 {
                continue;
            }
            let samples = ((len / (0.5 * nozzle)).ceil() as usize).clamp(1, 8);
            let d = [-s.n[0], -s.n[1]];
            for q in 0..samples {
                let t = (q as f64 + 0.5) / samples as f64;
                total_samples += 1;
                let o = [s.a[0] + dx * t + d[0] * eps, s.a[1] + dy * t + d[1] * eps];
                let e = [o[0] + d[0] * maxlen, o[1] + d[1] * maxlen];
                let cx0 = (((o[0].min(e[0]) - minx) / cell) as isize).clamp(0, gw as isize - 1) as usize;
                let cx1 = (((o[0].max(e[0]) - minx) / cell) as isize).clamp(0, gw as isize - 1) as usize;
                let cy0 = (((o[1].min(e[1]) - miny) / cell) as isize).clamp(0, gh as isize - 1) as usize;
                let cy1 = (((o[1].max(e[1]) - miny) / cell) as isize).clamp(0, gh as isize - 1) as usize;
                qid += 1;
                let mut best: Option<(f64, usize)> = None;
                for cy in cy0..=cy1 {
                    for cx in cx0..=cx1 {
                        let ci = cy * gw + cx;
                        for &sj in &items[counts[ci] as usize..counts[ci + 1] as usize] {
                            let sj = sj as usize;
                            if sj == si || seen[sj] == qid {
                                continue;
                            }
                            seen[sj] = qid;
                            let o2 = &segs[sj];
                            // only surfaces the ray leaves the solid through
                            if o2.n[0] * d[0] + o2.n[1] * d[1] <= 0.05 {
                                continue;
                            }
                            let (ex, ey) = (o2.b[0] - o2.a[0], o2.b[1] - o2.a[1]);
                            let denom = d[0] * ey - d[1] * ex;
                            if denom.abs() < 1e-12 {
                                continue;
                            }
                            let (wx, wy) = (o2.a[0] - o[0], o2.a[1] - o[1]);
                            let t_ray = (wx * ey - wy * ex) / denom;
                            let s_seg = (wx * d[1] - wy * d[0]) / denom;
                            if !(-1e-9..=1.0 + 1e-9).contains(&s_seg) || t_ray <= 0.0 || t_ray > maxlen {
                                continue;
                            }
                            if best.map_or(true, |(bt, _)| t_ray < bt) {
                                best = Some((t_ray, sj));
                            }
                        }
                    }
                }
                if let Some((tr, sj)) = best {
                    thin_samples += 1;
                    mark[segs[si].tri as usize] = true;
                    mark[segs[sj].tri as usize] = true;
                    min_th = min_th.min(tr + eps);
                }
            }
        }
    }

    let mut flags = flags;
    let mut area = 0.0;
    let mut cnt = 0usize;
    for i in 0..n {
        if mark[i] {
            cnt += 1;
            area += p.areas[i];
            if let Some(f) = flags.as_mut() {
                f[i] |= F_THIN;
            }
        }
    }
    sum.tris = cnt;
    sum.area_fraction = if p.surface_area > 0.0 { (area / p.surface_area).min(1.0) } else { 0.0 };
    sum.sample_fraction = if total_samples > 0 { thin_samples as f64 / total_samples as f64 } else { 0.0 };
    sum.min_thickness = min_th;
    sum
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::samples;

    fn thin_of(m: &crate::mesh::Mesh, nozzle: f64) -> (ThinSummary, Vec<u8>, Prepared) {
        let p = Prepared::new(m);
        let mut flags = vec![0u8; p.tris.len()];
        let s = analyze_thin(&p, &Mat3::IDENTITY, nozzle, 96, Some(&mut flags));
        (s, flags, p)
    }

    #[test]
    fn a_point_three_wall_is_thin_for_a_point_four_nozzle_but_not_for_point_two() {
        let (s4, flags, p) = thin_of(&samples::thin_wall(), 0.4);
        assert!(s4.tris > 0 && s4.area_fraction > 0.9, "{s4:?}");
        assert!((s4.min_thickness - 0.3).abs() < 0.01, "{s4:?}");
        assert!(s4.sample_fraction > 0.5);
        // the flagged faces are the two big side walls (normal +-Y)
        for (i, f) in flags.iter().enumerate() {
            if f & F_THIN != 0 {
                assert!(p.normals[i].y.abs() > 0.99, "flagged a non-wall face {:?}", p.normals[i]);
            }
        }
        let (s2, flags2, _) = thin_of(&samples::thin_wall(), 0.2);
        assert_eq!(s2.tris, 0, "{s2:?}");
        assert!(flags2.iter().all(|f| f & F_THIN == 0));
        assert!(s2.min_thickness.is_infinite());
        let (s6, _, _) = thin_of(&samples::thin_wall(), 0.6);
        assert!(s6.area_fraction > 0.9);
    }

    #[test]
    fn solid_parts_are_not_flagged() {
        for m in [samples::cube(), samples::rod(), samples::plate(), samples::bracket()] {
            let (s, _, _) = thin_of(&m, 0.4);
            assert_eq!(s.tris, 0, "{s:?}");
        }
    }

    #[test]
    fn needle_tip_of_the_r28_sample_is_found_but_stays_a_small_share() {
        let (s, _, _) = thin_of(&samples::r28_like(), 0.4);
        assert!(s.tris > 0);
        assert!(s.area_fraction < 0.05, "{s:?}");
        assert!(s.min_thickness < 0.4);
    }

    #[test]
    fn works_in_other_orientations_and_on_junk() {
        // the wall lying on its big face is a 0.3 mm plate: thin in Z, which this pass does not look at
        let p = Prepared::new(&samples::thin_wall());
        let lying = crate::math::down_rotation(Vec3::new(0.0, -1.0, 0.0));
        let s = analyze_thin(&p, &lying, 0.4, 96, None);
        assert_eq!(s.tris, 0, "{s:?}");
        // tilted: still found
        let s = analyze_thin(&p, &Mat3::rot_z(30.0), 0.4, 96, None);
        assert!(s.area_fraction > 0.9);
        // empty / nonsense nozzle
        let e = Prepared::new(&crate::mesh::Mesh::default());
        assert_eq!(analyze_thin(&e, &Mat3::IDENTITY, 0.4, 96, None).tris, 0);
        assert_eq!(analyze_thin(&p, &Mat3::IDENTITY, f64::NAN, 96, None).tris, 0);
        assert_eq!(analyze_thin(&p, &Mat3::IDENTITY, -1.0, 96, None).tris, 0);
    }
}
