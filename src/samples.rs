//! Procedurally generated sample parts (millimetres, Z up, resting on z = 0). Nothing here is read from disk.

use crate::math::Vec3;
use crate::mesh::Mesh;
use std::f64::consts::TAU;

/// Sample keys in menu order.
pub const KEYS: [&str; 6] = ["cube", "rod", "plate", "wall", "r28", "bracket"];

pub fn by_key(key: &str) -> Option<Mesh> {
    Some(match key {
        "cube" => cube(),
        "rod" => rod(),
        "plate" => plate(),
        "wall" => thin_wall(),
        "r28" => r28_like(),
        "bracket" => bracket(),
        _ => return None,
    })
}

/// Axis-aligned box with outward (counter-clockwise) winding.
pub fn cuboid(min: Vec3, max: Vec3) -> Mesh {
    let (x0, y0, z0, x1, y1, z1) = (min.x, min.y, min.z, max.x, max.y, max.z);
    let p = Vec3::new;
    let quads: [[Vec3; 4]; 6] = [
        [p(x0, y0, z1), p(x1, y0, z1), p(x1, y1, z1), p(x0, y1, z1)],
        [p(x0, y0, z0), p(x0, y1, z0), p(x1, y1, z0), p(x1, y0, z0)],
        [p(x1, y0, z0), p(x1, y1, z0), p(x1, y1, z1), p(x1, y0, z1)],
        [p(x0, y0, z0), p(x0, y0, z1), p(x0, y1, z1), p(x0, y1, z0)],
        [p(x0, y1, z0), p(x0, y1, z1), p(x1, y1, z1), p(x1, y1, z0)],
        [p(x0, y0, z0), p(x1, y0, z0), p(x1, y0, z1), p(x0, y0, z1)],
    ];
    let mut tris = Vec::with_capacity(12);
    for q in quads {
        tris.push([q[0], q[1], q[2]]);
        tris.push([q[0], q[2], q[3]]);
    }
    Mesh::new(tris)
}

fn signed_area(p: &[(f64, f64)]) -> f64 {
    let mut s = 0.0;
    for i in 0..p.len() {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        s += a.0 * b.1 - b.0 * a.1;
    }
    s * 0.5
}

fn cross2(a: (f64, f64), b: (f64, f64), c: (f64, f64)) -> f64 {
    (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
}

/// Ear clipping for a simple counter-clockwise polygon.
fn ear_clip(p: &[(f64, f64)]) -> Vec<[usize; 3]> {
    let mut idx: Vec<usize> = (0..p.len()).collect();
    let mut out = Vec::with_capacity(p.len().saturating_sub(2));
    let mut guard = 0;
    while idx.len() > 3 && guard < 100_000 {
        guard += 1;
        let m = idx.len();
        let mut clipped = false;
        for k in 0..m {
            let (i0, i1, i2) = (idx[(k + m - 1) % m], idx[k], idx[(k + 1) % m]);
            let (a, b, c) = (p[i0], p[i1], p[i2]);
            if cross2(a, b, c) <= 1e-12 {
                continue;
            }
            let blocked = idx.iter().any(|&j| {
                j != i0 && j != i1 && j != i2 && {
                    let q = p[j];
                    cross2(a, b, q) >= 0.0 && cross2(b, c, q) >= 0.0 && cross2(c, a, q) >= 0.0
                }
            });
            if !blocked {
                out.push([i0, i1, i2]);
                idx.remove(k);
                clipped = true;
                break;
            }
        }
        if !clipped {
            break;
        }
    }
    if idx.len() == 3 {
        out.push([idx[0], idx[1], idx[2]]);
    }
    out
}

/// Extrude a simple polygon given in the XY plane along +Z from 0 to `depth`.
pub fn extrude(profile: &[(f64, f64)], depth: f64) -> Mesh {
    let mut pts: Vec<(f64, f64)> = profile.to_vec();
    if signed_area(&pts) < 0.0 {
        pts.reverse();
    }
    let n = pts.len();
    let v = |i: usize, z: f64| Vec3::new(pts[i].0, pts[i].1, z);
    let mut tris = Vec::new();
    for t in ear_clip(&pts) {
        tris.push([v(t[0], depth), v(t[1], depth), v(t[2], depth)]);
        tris.push([v(t[0], 0.0), v(t[2], 0.0), v(t[1], 0.0)]);
    }
    for i in 0..n {
        let j = (i + 1) % n;
        tris.push([v(i, 0.0), v(j, 0.0), v(j, depth)]);
        tris.push([v(i, 0.0), v(j, depth), v(i, depth)]);
    }
    Mesh::new(tris)
}

/// Solid of revolution about Z. `profile` is a list of (radius, z) from bottom to top; both ends are capped.
pub fn lathe(profile: &[(f64, f64)], segs: usize) -> Mesh {
    let ring = |i: usize, j: usize| {
        let th = TAU * (j % segs) as f64 / segs as f64;
        Vec3::new(profile[i].0 * th.cos(), profile[i].0 * th.sin(), profile[i].1)
    };
    let mut tris = Vec::new();
    for i in 0..profile.len() - 1 {
        for j in 0..segs {
            let (a, b, c, d) = (ring(i, j), ring(i, j + 1), ring(i + 1, j + 1), ring(i + 1, j));
            tris.push([a, b, c]);
            tris.push([a, c, d]);
        }
    }
    let last = profile.len() - 1;
    let bottom = Vec3::new(0.0, 0.0, profile[0].1);
    let top = Vec3::new(0.0, 0.0, profile[last].1);
    for j in 0..segs {
        tris.push([bottom, ring(0, j + 1), ring(0, j)]);
        tris.push([top, ring(last, j), ring(last, j + 1)]);
    }
    Mesh::new(tris)
}

/// 20 mm cube.
pub fn cube() -> Mesh {
    cuboid(Vec3::new(-10.0, -10.0, 0.0), Vec3::new(10.0, 10.0, 20.0))
}

/// Standing rod, 3 x 3 x 60 mm.
pub fn rod() -> Mesh {
    cuboid(Vec3::new(-1.5, -1.5, 0.0), Vec3::new(1.5, 1.5, 60.0))
}

/// Flat plate, 60 x 40 x 3 mm.
pub fn plate() -> Mesh {
    cuboid(Vec3::new(-30.0, -20.0, 0.0), Vec3::new(30.0, 20.0, 3.0))
}

/// Free-standing thin wall, 30 x 0.3 x 20 mm.
pub fn thin_wall() -> Mesh {
    cuboid(Vec3::new(-15.0, -0.15, 0.0), Vec3::new(15.0, 0.15, 20.0))
}

/// Radius of the tip facet of the R28-like sample (a 24-gon of this circumradius has an area of about 0.1 mm^2).
pub const R28_TIP_RADIUS: f64 = 0.18;
pub const R28_HEIGHT: f64 = 49.0;
pub const R28_TOP_RADIUS: f64 = 9.4;

/// A pointed part, 49 mm tall, that rests on a ~0.1 mm^2 tip facet as modelled, with a wide flat top.
/// Every surface is steeper than 45 degrees from horizontal only at the tip cap, so the overhang
/// is negligible in both the tip-down and the flat-top-down orientation.
pub fn r28_like() -> Mesh {
    let n = 28;
    let profile: Vec<(f64, f64)> = (0..=n)
        .map(|i| {
            let t = i as f64 / n as f64;
            (R28_TIP_RADIUS + (R28_TOP_RADIUS - R28_TIP_RADIUS) * t.powf(1.35), R28_HEIGHT * t)
        })
        .collect();
    lathe(&profile, 24)
}

/// An inverted L bracket (profile extruded 20 mm): the arm overhangs and pulls the centre of mass
/// outside the column footprint when it stands on the column.
pub fn bracket() -> Mesh {
    let profile = [(0.0, 0.0), (8.0, 0.0), (8.0, 32.0), (40.0, 32.0), (40.0, 40.0), (0.0, 40.0)];
    // profile y -> world Z, extrusion axis -> world -Y (a proper rotation about X)
    extrude(&profile, 20.0).mapped(|p| Vec3::new(p.x, 10.0 - p.z, p.y), false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Prepared;

    #[test]
    fn every_sample_is_a_closed_outward_solid_resting_on_the_bed() {
        let expect_volume = [8000.0, 540.0, 7200.0, 180.0, 0.0, 11520.0];
        for (key, vol) in KEYS.iter().zip(expect_volume) {
            let m = by_key(key).unwrap();
            let p = Prepared::new(&m);
            assert!(p.closed, "{key} should be closed");
            assert!(!p.flipped, "{key} should already have outward winding");
            assert_eq!(p.dropped, 0, "{key}");
            assert!(p.bounds.min.z.abs() < 1e-9, "{key} rests on z=0");
            if vol > 0.0 {
                assert!((p.volume - vol).abs() < 1e-6, "{key}: {} vs {vol}", p.volume);
            } else {
                assert!(p.volume > 1000.0 && p.volume < 6000.0, "{key}: {}", p.volume);
            }
        }
        assert!(by_key("nope").is_none());
    }

    #[test]
    fn r28_tip_facet_is_about_a_tenth_of_a_square_millimetre() {
        let m = r28_like();
        let tip: f64 = m
            .tris
            .iter()
            .filter(|t| t.iter().all(|v| v.z.abs() < 1e-9))
            .map(|t| (t[1] - t[0]).cross(t[2] - t[0]).len() * 0.5)
            .sum();
        assert!((tip - 0.1).abs() < 0.01, "tip facet area {tip}");
        let p = Prepared::new(&m);
        assert!((p.bounds.size().z - 49.0).abs() < 1e-9);
        assert!((p.bounds.size().x - 2.0 * R28_TOP_RADIUS).abs() < 0.2);
    }

    #[test]
    fn extrude_triangulates_a_concave_polygon_without_gaps() {
        let l = [(0.0, 0.0), (4.0, 0.0), (4.0, 1.0), (1.0, 1.0), (1.0, 3.0), (0.0, 3.0)];
        let m = extrude(&l, 2.0);
        let p = Prepared::new(&m);
        assert!(p.closed);
        assert!((p.volume - 12.0).abs() < 1e-9); // area 6 * depth 2
        // clockwise input gives the same solid
        let mut cw = l;
        cw.reverse();
        let q = Prepared::new(&extrude(&cw, 2.0));
        assert!(q.closed && (q.volume - 12.0).abs() < 1e-9);
    }
}
