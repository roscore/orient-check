//! Orientation analysis: bed contact, tip-over risk, overhang / support estimate, and the verdict.
//!
//! Everything here is a heuristic on the triangle soup; it is not a slicer. Conventions:
//! the orientation is a rotation matrix whose third row is the world "up" axis expressed in model
//! coordinates, so the world height of a model point v is rot.r[2].dot(v) minus the lowest such value.

use crate::math::*;
use crate::mesh::Prepared;

/// Per-triangle flag bits written for the renderer.
pub const F_CONTACT: u8 = 1;
pub const F_OVERHANG: u8 = 2;
pub const F_THIN: u8 = 4;

/// Faces tilted more than this away from straight down never count as bed contact.
pub const CONTACT_TILT_DEG: f64 = 10.0;

// Verdict thresholds (documented in the README).
pub const TINY_CONTACT_MM2: f64 = 1.0;
pub const SLENDER_RISKY: f64 = 8.0;
pub const SLENDER_FAIL: f64 = 30.0;
pub const BASE_RISKY: f64 = 0.003;
pub const BASE_FAIL: f64 = 0.0005;
pub const SUPPORT_RISKY: f64 = 35.0;
pub const SUPPORT_FAIL: f64 = 300.0;
pub const THIN_RISKY: f64 = 0.05;
pub const THIN_FAIL: f64 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    /// A face counts as touching the bed when all its vertices are within this many mm of the lowest point.
    pub tol: f64,
    /// Critical overhang angle measured from vertical (degrees).
    pub overhang_deg: f64,
    /// Nozzle width in mm; walls thinner than this are flagged.
    pub nozzle: f64,
}

impl Default for Params {
    fn default() -> Params {
        Params { tol: 0.05, overhang_deg: 45.0, nozzle: 0.4 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThinSummary {
    /// Triangles adjacent to a thin sample.
    pub tris: usize,
    /// Share of the surface area that is flagged, 0..1.
    pub area_fraction: f64,
    /// Share of the probe samples that found a thin wall, 0..1.
    pub sample_fraction: f64,
    /// Thinnest wall found, mm (infinite when none).
    pub min_thickness: f64,
    pub levels: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Printable,
    Risky,
    Fail,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reason {
    Empty,
    NoContact,
    TinyContact { area: f64, height: f64 },
    TipOver { ratio: f64 },
    NarrowBase { ratio: f64 },
    ComOutside { dist: f64 },
    Support { share: f64 },
    ThinWalls { fraction: f64 },
    Ok,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fix {
    None,
    LayFlat,
    Reorient,
    Thicken,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Verdict {
    pub level: Level,
    pub reason: Reason,
    pub fix: Fix,
}

#[derive(Clone, Debug)]
pub struct Metrics {
    pub valid: bool,
    /// Height of the part above the bed (mm).
    pub height: f64,
    /// Upper bound of the XY extents (from the rotated bounding box), mm.
    pub extent: [f64; 2],
    /// World z of the model pivot (bbox centre) once the part is dropped onto the bed.
    pub lift: f64,
    pub contact_area: f64,
    pub contact_tris: usize,
    /// Convex hull of the contact vertices, XY relative to the pivot.
    pub hull: Vec<P2>,
    pub hull_area: f64,
    pub min_width: f64,
    /// height / min_width (capped at 999; 999 also when there is no usable contact).
    pub slenderness: f64,
    /// Centre of mass: XY relative to the pivot, z above the bed.
    pub com: Vec3,
    pub com_inside: bool,
    /// Distance from the CoM (projected on the bed) to the nearest hull edge: positive inside, negative outside.
    pub com_margin: f64,
    /// Angle the part can be tilted about its footprint edge before it tips (degrees; 0 when the CoM is outside).
    pub tip_angle: f64,
    pub overhang_area: f64,
    pub overhang_tris: usize,
    pub support_volume: f64,
    /// Support volume as a percentage of the part volume.
    pub support_share: f64,
    pub surface_area: f64,
    pub volume: f64,
    pub closed: bool,
    /// Reference cross-section used to judge how much of the part actually touches the bed.
    pub ref_area: f64,
    pub thin: Option<ThinSummary>,
    pub verdict: Verdict,
}

impl Metrics {
    pub fn invalid() -> Metrics {
        Metrics {
            valid: false,
            height: 0.0,
            extent: [0.0, 0.0],
            lift: 0.0,
            contact_area: 0.0,
            contact_tris: 0,
            hull: Vec::new(),
            hull_area: 0.0,
            min_width: 0.0,
            slenderness: 999.0,
            com: Vec3::ZERO,
            com_inside: false,
            com_margin: 0.0,
            tip_angle: 0.0,
            overhang_area: 0.0,
            overhang_tris: 0,
            support_volume: 0.0,
            support_share: 0.0,
            surface_area: 0.0,
            volume: 0.0,
            closed: false,
            ref_area: 0.0,
            thin: None,
            verdict: Verdict { level: Level::Fail, reason: Reason::Empty, fix: Fix::None },
        }
    }

    /// Distance the CoM lies outside the contact footprint (0 when inside).
    pub fn com_outside_dist(&self) -> f64 {
        (-self.com_margin).max(0.0)
    }

    /// Attach the thin-wall result and refresh the verdict.
    pub fn set_thin(&mut self, t: ThinSummary) {
        self.thin = Some(t);
        self.verdict = classify(self);
    }
}

/// Exact XY extents of the rotated vertex set (O(n); the UI calls this once per orientation change).
pub fn rotated_extents(p: &Prepared, rot: &Mat3) -> [f64; 3] {
    if p.tris.is_empty() {
        return [0.0; 3];
    }
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for t in &p.tris {
        for v in t {
            for k in 0..3 {
                let x = rot.r[k].dot(*v);
                lo[k] = lo[k].min(x);
                hi[k] = hi[k].max(x);
            }
        }
    }
    [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]]
}

/// Analyse one orientation. When `flags` is given (one byte per triangle) it receives the
/// F_CONTACT / F_OVERHANG bits (F_THIN is cleared; the thin pass sets it afterwards).
pub fn analyze(p: &Prepared, rot: &Mat3, params: &Params, flags: Option<&mut [u8]>) -> Metrics {
    let mut flags = flags;
    if let Some(f) = flags.as_mut() {
        f.fill(0);
    }
    if p.tris.is_empty() {
        return Metrics::invalid();
    }
    let (r0, r1, r2) = (rot.r[0], rot.r[1], rot.r[2]);
    let c = p.bounds.center();

    let mut zmin = f64::INFINITY;
    let mut zmax = f64::NEG_INFINITY;
    for t in &p.tris {
        for v in t {
            let z = r2.dot(*v);
            if z < zmin {
                zmin = z;
            }
            if z > zmax {
                zmax = z;
            }
        }
    }
    let height = zmax - zmin;

    let cos_tilt = CONTACT_TILT_DEG.to_radians().cos();
    let sin_thr = params.overhang_deg.to_radians().sin();
    let tol = params.tol.max(0.0);

    let mut contact_area = 0.0;
    let mut contact_tris = 0usize;
    let mut pts: Vec<P2> = Vec::new();
    let mut overhang_area = 0.0;
    let mut overhang_tris = 0usize;
    let mut support_volume = 0.0;

    for i in 0..p.tris.len() {
        let nz = r2.dot(p.normals[i]);
        if nz >= 0.0 {
            continue;
        }
        let t = &p.tris[i];
        let z0 = r2.dot(t[0]) - zmin;
        let z1 = r2.dot(t[1]) - zmin;
        let z2 = r2.dot(t[2]) - zmin;
        let a = p.areas[i];
        if nz <= -cos_tilt && z0 <= tol && z1 <= tol && z2 <= tol {
            contact_area += a;
            contact_tris += 1;
            for v in t {
                let d = *v - c;
                pts.push([r0.dot(d), r1.dot(d)]);
            }
            if let Some(f) = flags.as_mut() {
                f[i] |= F_CONTACT;
            }
        } else if -nz > sin_thr + 1e-9 {
            overhang_area += a;
            overhang_tris += 1;
            support_volume += a * (-nz) * ((z0 + z1 + z2) / 3.0);
            if let Some(f) = flags.as_mut() {
                f[i] |= F_OVERHANG;
            }
        }
    }

    let hull = convex_hull(pts);
    let hull_area = polygon_area(&hull);
    let width = if hull.len() >= 3 { min_width(&hull) } else { 0.0 };
    let slenderness = if contact_area <= 1e-9 || width <= 1e-9 { 999.0 } else { (height / width).min(999.0) };

    // centre of mass relative to the pivot, height above the bed
    let dcom = p.centroid - c;
    let com = Vec3::new(r0.dot(dcom), r1.dot(dcom), r2.dot(p.centroid) - zmin);
    let com_xy = [com.x, com.y];
    let eps = 1e-7 + 1e-5 * p.bounds.diag();
    let (com_inside, com_margin) = if hull.len() >= 3 {
        let mut margin = f64::INFINITY;
        for k in 0..hull.len() {
            let (a, b) = (hull[k], hull[(k + 1) % hull.len()]);
            let e = [b[0] - a[0], b[1] - a[1]];
            let l = (e[0] * e[0] + e[1] * e[1]).sqrt().max(1e-300);
            margin = margin.min((e[0] * (com_xy[1] - a[1]) - e[1] * (com_xy[0] - a[0])) / l);
        }
        if margin >= -eps {
            (true, margin.max(0.0))
        } else {
            (false, -dist_to_hull(&hull, com_xy))
        }
    } else if hull.is_empty() {
        (false, 0.0)
    } else {
        let d = dist_to_hull(&hull, com_xy);
        (d <= eps, -d)
    };
    let tip_angle = if com_inside && com.z > 1e-9 { (com_margin / com.z).atan().to_degrees() } else { 0.0 };

    let size = p.bounds.size();
    let ext = |r: Vec3| r.x.abs() * size.x + r.y.abs() * size.y + r.z.abs() * size.z;
    let extent = [ext(r0), ext(r1)];
    let ref_area = if p.closed && p.volume > 0.0 && height > 1e-9 { p.volume / height } else { extent[0] * extent[1] };
    let vol_ref = if p.closed && p.volume > 0.0 { p.volume } else { (0.2 * size.x * size.y * size.z).max(p.volume) };
    let support_share = if vol_ref > 1e-12 { support_volume / vol_ref * 100.0 } else { 0.0 };

    let mut m = Metrics {
        valid: true,
        height,
        extent,
        lift: r2.dot(c) - zmin,
        contact_area,
        contact_tris,
        hull,
        hull_area,
        min_width: width,
        slenderness,
        com,
        com_inside,
        com_margin,
        tip_angle,
        overhang_area,
        overhang_tris,
        support_volume,
        support_share,
        surface_area: p.surface_area,
        volume: p.volume,
        closed: p.closed,
        ref_area,
        thin: None,
        verdict: Verdict { level: Level::Printable, reason: Reason::Ok, fix: Fix::None },
    };
    m.verdict = classify(&m);
    m
}

/// analyze + the thin-wall pass (used by tests and the search; the UI runs the two separately).
pub fn analyze_full(p: &Prepared, rot: &Mat3, params: &Params, thin_levels: usize, flags: Option<&mut [u8]>) -> Metrics {
    let mut flags = flags;
    let mut m = analyze(p, rot, params, flags.as_deref_mut());
    if m.valid {
        let t = crate::thin::analyze_thin(p, rot, params.nozzle, thin_levels, flags);
        m.set_thin(t);
    }
    m
}

/// Turn the numbers into ONE verdict, ONE reason and ONE fix: the highest severity wins and
/// ties go to the more fundamental problem (bed contact before tip-over before support ...).
pub fn classify(m: &Metrics) -> Verdict {
    if !m.valid {
        return Verdict { level: Level::Fail, reason: Reason::Empty, fix: Fix::None };
    }
    let mut found: Vec<(Level, u8, Reason, Fix)> = Vec::new();
    let has_contact = m.contact_area > 1e-9;

    if !has_contact {
        found.push((Level::Fail, 0, Reason::NoContact, Fix::LayFlat));
    } else {
        if m.contact_area < TINY_CONTACT_MM2 && m.height > 2.0 {
            found.push((Level::Fail, 0, Reason::TinyContact { area: m.contact_area, height: m.height }, Fix::LayFlat));
        }
        if m.slenderness >= SLENDER_FAIL {
            found.push((Level::Fail, 1, Reason::TipOver { ratio: m.slenderness }, Fix::LayFlat));
        } else if m.slenderness >= SLENDER_RISKY {
            found.push((Level::Risky, 1, Reason::TipOver { ratio: m.slenderness }, Fix::LayFlat));
        }
        if m.height > 5.0 {
            let ratio = m.contact_area / (m.height * m.height);
            if ratio < BASE_FAIL {
                found.push((Level::Fail, 2, Reason::NarrowBase { ratio }, Fix::LayFlat));
            } else if ratio < BASE_RISKY {
                found.push((Level::Risky, 2, Reason::NarrowBase { ratio }, Fix::LayFlat));
            }
        }
        if !m.com_inside {
            found.push((Level::Risky, 3, Reason::ComOutside { dist: m.com_outside_dist() }, Fix::Reorient));
        }
    }
    if m.support_share >= SUPPORT_FAIL {
        found.push((Level::Fail, 4, Reason::Support { share: m.support_share }, Fix::Reorient));
    } else if m.support_share >= SUPPORT_RISKY {
        found.push((Level::Risky, 4, Reason::Support { share: m.support_share }, Fix::Reorient));
    }
    if let Some(t) = m.thin {
        if t.area_fraction >= THIN_FAIL {
            found.push((Level::Fail, 5, Reason::ThinWalls { fraction: t.area_fraction }, Fix::Thicken));
        } else if t.area_fraction >= THIN_RISKY {
            found.push((Level::Risky, 5, Reason::ThinWalls { fraction: t.area_fraction }, Fix::Thicken));
        }
    }
    match found.into_iter().max_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1))) {
        Some((level, _, reason, fix)) => Verdict { level, reason, fix },
        None => Verdict { level: Level::Printable, reason: Reason::Ok, fix: Fix::None },
    }
}

/// Index of each entry of `component_levels`.
pub const COMP_CONTACT: usize = 0;
pub const COMP_TIP: usize = 1;
pub const COMP_COM: usize = 2;
pub const COMP_SUPPORT: usize = 3;
pub const COMP_THIN: usize = 4;

/// Severity of each single measurement (bed contact, tip-over, centre of mass, support, thin walls),
/// used to colour the detail rows. It applies the same thresholds as `classify`.
pub fn component_levels(m: &Metrics) -> [Level; 5] {
    if !m.valid {
        return [Level::Fail; 5];
    }
    let mut out = [Level::Printable; 5];
    if m.contact_area <= 1e-9 {
        out[COMP_CONTACT] = Level::Fail;
        out[COMP_TIP] = Level::Fail;
        out[COMP_COM] = Level::Fail;
    } else {
        let ratio = m.contact_area / (m.height * m.height).max(1e-12);
        out[COMP_CONTACT] = if (m.contact_area < TINY_CONTACT_MM2 && m.height > 2.0) || (m.height > 5.0 && ratio < BASE_FAIL) {
            Level::Fail
        } else if m.height > 5.0 && ratio < BASE_RISKY {
            Level::Risky
        } else {
            Level::Printable
        };
        out[COMP_TIP] = if m.slenderness >= SLENDER_FAIL {
            Level::Fail
        } else if m.slenderness >= SLENDER_RISKY {
            Level::Risky
        } else {
            Level::Printable
        };
        out[COMP_COM] = if m.com_inside { Level::Printable } else { Level::Risky };
    }
    out[COMP_SUPPORT] = if m.support_share >= SUPPORT_FAIL {
        Level::Fail
    } else if m.support_share >= SUPPORT_RISKY {
        Level::Risky
    } else {
        Level::Printable
    };
    if let Some(t) = m.thin {
        out[COMP_THIN] = if t.area_fraction >= THIN_FAIL {
            Level::Fail
        } else if t.area_fraction >= THIN_RISKY {
            Level::Risky
        } else {
            Level::Printable
        };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Mesh;
    use crate::samples;

    fn prep(m: &Mesh) -> Prepared {
        Prepared::new(m)
    }

    fn id_metrics(m: &Mesh) -> Metrics {
        analyze_full(&prep(m), &Mat3::IDENTITY, &Params::default(), 96, None)
    }

    #[test]
    fn cube_is_printable_with_full_face_contact() {
        let m = id_metrics(&samples::cube());
        assert_eq!(m.verdict.level, Level::Printable);
        assert_eq!(m.verdict.reason, Reason::Ok);
        assert!((m.contact_area - 400.0).abs() < 1e-6);
        assert!((m.height - 20.0).abs() < 1e-9);
        assert!((m.slenderness - 1.0).abs() < 1e-9);
        assert!(m.com_inside && (m.com.z - 10.0).abs() < 1e-9);
        assert!((m.tip_angle - 45.0).abs() < 1e-6);
        assert_eq!(m.overhang_tris, 0);
        assert_eq!(m.support_share, 0.0);
    }

    #[test]
    fn standing_rod_is_risky_because_it_tips() {
        let m = id_metrics(&samples::rod());
        assert_eq!(m.verdict.level, Level::Risky);
        assert!(matches!(m.verdict.reason, Reason::TipOver { ratio } if (ratio - 20.0).abs() < 1e-6), "{:?}", m.verdict);
        assert_eq!(m.verdict.fix, Fix::LayFlat);
        assert!((m.contact_area - 9.0).abs() < 1e-9);
        assert!(m.tip_angle < 4.0);
    }

    #[test]
    fn flat_plate_is_printable_with_large_contact() {
        let m = id_metrics(&samples::plate());
        assert_eq!(m.verdict.level, Level::Printable);
        assert!((m.contact_area - 2400.0).abs() < 1e-6);
        assert!(m.slenderness < 0.2);
    }

    #[test]
    fn r28_like_on_its_tip_fails_for_lack_of_contact() {
        let m = id_metrics(&samples::r28_like());
        assert_eq!(m.verdict.level, Level::Fail);
        assert!(matches!(m.verdict.reason, Reason::TinyContact { .. }), "{:?}", m.verdict);
        assert!(m.contact_area > 0.09 && m.contact_area < 0.11, "{}", m.contact_area);
        assert!((m.height - 49.0).abs() < 1e-9);
        // The sample is deliberately free of overhang in this orientation
        assert!(m.overhang_area / m.surface_area < 0.02, "overhang {}", m.overhang_area);
    }

    #[test]
    fn standing_thin_wall_fails_and_the_bracket_shows_com_outside() {
        let w = id_metrics(&samples::thin_wall());
        assert_eq!(w.verdict.level, Level::Fail);
        assert!(matches!(w.verdict.reason, Reason::TipOver { .. }));
        let b = id_metrics(&samples::bracket());
        assert!(!b.com_inside, "centre of mass should fall outside the 8 mm column footprint");
        assert_eq!(b.verdict.level, Level::Risky);
        assert!(matches!(b.verdict.reason, Reason::ComOutside { dist } if dist > 3.0), "{:?}", b.verdict);
        assert!(b.support_share > 100.0, "arm needs a lot of support: {}", b.support_share);
    }

    #[test]
    fn overhang_threshold_boundaries() {
        // 10 x 10 x 30 box tipped about Y: the 10x10 end face and the 10x30 side face
        // sit 46 and 44 degrees from vertical at a 44 degree tilt (and the other way round at 46).
        let bx = samples::cuboid(Vec3::new(-5.0, -5.0, 0.0), Vec3::new(5.0, 5.0, 30.0));
        let p = prep(&bx);
        let at = |tilt: f64, thr: f64| {
            let params = Params { overhang_deg: thr, ..Params::default() };
            analyze(&p, &Mat3::rot_y(tilt), &params, None).overhang_area
        };
        assert!((at(44.0, 45.0) - 100.0).abs() < 1e-6, "{}", at(44.0, 45.0));
        assert!((at(46.0, 45.0) - 300.0).abs() < 1e-6, "{}", at(46.0, 45.0));
        assert!((at(44.0, 40.0) - 400.0).abs() < 1e-6);
        assert!(at(44.0, 50.0).abs() < 1e-9);
        // exactly at the threshold the face is NOT an overhang (printable as is)
        assert!(at(45.0, 45.0).abs() < 1e-9);
        // flags mark exactly the overhanging triangles
        let mut flags = vec![0u8; p.tris.len()];
        let m = analyze(&p, &Mat3::rot_y(44.0), &Params::default(), Some(&mut flags));
        assert_eq!(flags.iter().filter(|f| **f & F_OVERHANG != 0).count(), m.overhang_tris);
        assert_eq!(m.overhang_tris, 2);
        assert_eq!(m.contact_tris, 0);
    }

    #[test]
    fn contact_tolerance_and_tilt_limit() {
        let bx = samples::cuboid(Vec3::new(-10.0, -10.0, 0.0), Vec3::new(10.0, 10.0, 10.0));
        let p = prep(&bx);
        // 0.1 deg tilt lifts the far edge of a 20 mm face by 0.035 mm: still contact at 0.05 mm tolerance...
        let m = analyze(&p, &Mat3::rot_y(0.1), &Params::default(), None);
        assert!((m.contact_area - 400.0).abs() < 1e-6, "{}", m.contact_area);
        // ...but not at 0.01 mm
        let strict = Params { tol: 0.01, ..Params::default() };
        assert_eq!(analyze(&p, &Mat3::rot_y(0.1), &strict, None).contact_tris, 0);
        // a face tilted 20 degrees is never contact, however loose the tolerance
        let loose = Params { tol: 100.0, ..Params::default() };
        assert_eq!(analyze(&p, &Mat3::rot_y(20.0), &loose, None).contact_tris, 0);
    }

    #[test]
    fn classification_priorities_and_levels() {
        let mut m = id_metrics(&samples::cube());
        assert_eq!(classify(&m).level, Level::Printable);
        m.support_share = 50.0;
        assert_eq!(classify(&m), Verdict { level: Level::Risky, reason: Reason::Support { share: 50.0 }, fix: Fix::Reorient });
        m.support_share = 400.0;
        assert_eq!(classify(&m).level, Level::Fail);
        m.com_inside = false;
        m.com_margin = -3.0;
        // same Fail severity would go to support (prio 4); the lower-priority CoM Risky must not win
        assert!(matches!(classify(&m).reason, Reason::Support { .. }));
        m.support_share = 0.0;
        assert!(matches!(classify(&m).reason, Reason::ComOutside { dist } if (dist - 3.0).abs() < 1e-9));
        m.com_inside = true;
        m.slenderness = 8.0;
        assert_eq!(classify(&m).level, Level::Risky);
        m.slenderness = 30.0;
        assert_eq!(classify(&m).level, Level::Fail);
        m.slenderness = 1.0;
        m.set_thin(ThinSummary { tris: 4, area_fraction: 0.6, sample_fraction: 0.5, min_thickness: 0.2, levels: 10 });
        assert!(matches!(m.verdict.reason, Reason::ThinWalls { .. }) && m.verdict.level == Level::Fail && m.verdict.fix == Fix::Thicken);
    }

    #[test]
    fn degenerate_input_never_panics_and_stays_finite() {
        let params = Params::default();
        let empty = analyze(&prep(&Mesh::default()), &Mat3::IDENTITY, &params, None);
        assert!(!empty.valid);
        assert_eq!(empty.verdict.reason, Reason::Empty);

        let nan = Mesh::new(vec![[Vec3::new(f64::NAN, 0.0, 0.0), Vec3::X, Vec3::Y]]);
        let m = analyze_full(&prep(&nan), &Mat3::rot_x(33.0), &params, 96, None);
        assert!(!m.valid);

        let flat = Mesh::new(vec![[Vec3::ZERO, Vec3::X, Vec3::new(2.0, 0.0, 0.0)]]);
        assert!(!analyze(&prep(&flat), &Mat3::IDENTITY, &params, None).valid);

        // a single triangle lying flat: valid but zero height, everything finite
        let tri = Mesh::new(vec![[Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0), Vec3::X]]);
        let m = analyze_full(&prep(&tri), &Mat3::IDENTITY, &params, 96, None);
        assert!(m.valid);
        for v in [m.height, m.contact_area, m.slenderness, m.support_share, m.ref_area, m.com.x, m.com.y, m.com.z, m.tip_angle, m.com_margin] {
            assert!(v.is_finite(), "non-finite metric in {m:?}");
        }
        // absurd parameters are survivable too
        let odd = Params { tol: -1.0, overhang_deg: 400.0, nozzle: 0.0 };
        let m = analyze_full(&prep(&samples::cube()), &Mat3::IDENTITY, &odd, 96, None);
        assert!(m.valid && m.height.is_finite());
    }

    #[test]
    fn component_levels_follow_the_verdict_thresholds() {
        let rod = id_metrics(&samples::rod());
        let lv = component_levels(&rod);
        assert_eq!(lv[COMP_TIP], Level::Risky);
        assert_eq!(lv[COMP_SUPPORT], Level::Printable);
        let cube = component_levels(&id_metrics(&samples::cube()));
        assert!(cube.iter().all(|l| *l == Level::Printable), "{:?}", cube);
        let r28 = component_levels(&id_metrics(&samples::r28_like()));
        assert_eq!(r28[COMP_CONTACT], Level::Fail);
        assert!(component_levels(&Metrics::invalid()).iter().all(|l| *l == Level::Fail));
    }
}
