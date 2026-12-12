//! Orientation search: which way up should this part be printed?
//!
//! Candidates are the normals of the large faces, the six axes and a Fibonacci cloud on the sphere
//! (about 400 directions, one every ~10 degrees). Each candidate is scored by a weighted cost that mixes
//! tip-over risk, bed contact, support volume, overhang area, thin walls, height and centre of mass.
//! The search is a state machine that does a bounded amount of work per `step` call so the
//! browser stays responsive on big meshes:
//!   phase 0: every candidate on the full mesh (or on a reduced copy above 40k triangles), no thin pass;
//!   phase 1: the best dozen, angle-distinct, again on the full mesh including the thin pass.
//! The score shown to the user is 100 * exp(-0.9 * cost): 100 is a flawless pose, ~35 is a standing rod.

use std::collections::HashMap;
use std::rc::Rc;

use crate::analysis::{analyze, analyze_full, Level, Metrics, Params, SLENDER_FAIL, TINY_CONTACT_MM2};
use crate::math::*;
use crate::mesh::Prepared;

pub const FIBONACCI_POINTS: usize = 400;
pub const MAX_FACE_CANDIDATES: usize = 24;
/// Above this many triangles phase 0 works on a reduced copy.
pub const COARSE_ABOVE: usize = 40_000;
pub const COARSE_TARGET: usize = 16_000;
pub const REFINE_COUNT: usize = 12;
pub const REFINE_THIN_LEVELS: usize = 16;
pub const TOP_N: usize = 3;
/// Recommendations must differ by at least this angle (degrees).
pub const DISTINCT_DEG: f64 = 8.0;

#[derive(Clone, Debug)]
pub struct Recommendation {
    /// Model-space direction that ends up facing the bed.
    pub down: Vec3,
    pub rot: Mat3,
    pub cost: f64,
    /// 0..100, higher is better.
    pub score: f64,
    pub metrics: Metrics,
}

pub fn score_of_cost(cost: f64) -> f64 {
    100.0 * (-0.9 * cost).exp()
}

/// The cost of one pose (lower is better). `diag` is the bounding-box diagonal of the part.
pub fn cost_of(m: &Metrics, diag: f64) -> f64 {
    if !m.valid {
        return 99.0;
    }
    let tip = (m.slenderness.max(1.0).ln() / SLENDER_FAIL.ln()).clamp(0.0, 1.6);
    let contact = if m.ref_area > 1e-12 { (m.contact_area / m.ref_area).min(1.0) } else { 0.0 };
    let overhang = if m.surface_area > 1e-12 { m.overhang_area / m.surface_area } else { 0.0 };
    let tall = if diag > 1e-12 { m.height / diag } else { 0.0 };
    let mut cost = tip + 0.8 * (1.0 - contact) + 0.9 * (m.support_share / 100.0).min(2.5) + 0.5 * overhang + 0.25 * tall;
    if let Some(t) = m.thin {
        cost += 0.35 * t.area_fraction;
    }
    if m.hull.len() >= 3 && !m.com_inside {
        cost += 0.3 + (m.com_outside_dist() / m.height.max(1e-9)).min(0.5);
    }
    if m.contact_area <= 1e-9 || (m.height > 2.0 && m.contact_area < TINY_CONTACT_MM2) {
        cost += 2.0;
    }
    cost
}

/// Score one pose completely (including the thin pass). Used for the cards and for the current pose.
pub fn evaluate(p: &Prepared, rot: &Mat3, params: &Params, thin_levels: usize) -> Recommendation {
    let m = analyze_full(p, rot, params, thin_levels, None);
    let cost = cost_of(&m, p.bounds.diag());
    Recommendation { down: -rot.r[2], rot: *rot, cost, score: score_of_cost(cost), metrics: m }
}

/// Directions to try, as model-space "down" vectors.
pub fn candidates(p: &Prepared) -> Vec<Vec3> {
    let mut out: Vec<Vec3> = Vec::new();
    if p.tris.is_empty() {
        return out;
    }
    let near = |out: &[Vec3], d: Vec3, deg: f64| {
        let c = deg.to_radians().cos();
        out.iter().any(|o| o.dot(d) >= c)
    };

    // large faces: cluster the normals on a 0.02 grid, weigh by area
    let mut clusters: HashMap<(i32, i32, i32), (f64, Vec3)> = HashMap::new();
    for (n, a) in p.normals.iter().zip(&p.areas) {
        let key = ((n.x * 50.0).round() as i32, (n.y * 50.0).round() as i32, (n.z * 50.0).round() as i32);
        let e = clusters.entry(key).or_insert((0.0, Vec3::ZERO));
        e.0 += *a;
        e.1 += *n * *a;
    }
    let mut list: Vec<((i32, i32, i32), f64, Vec3)> = clusters.into_iter().map(|(k, (a, s))| (k, a, s)).collect();
    list.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    let min_area = 0.002 * p.surface_area;
    for (_, area, sum) in list {
        if out.len() >= MAX_FACE_CANDIDATES || area < min_area {
            break;
        }
        if let Some(d) = sum.normalized() {
            if !near(&out, d, 1.5) {
                out.push(d);
            }
        }
    }

    for d in [Vec3::X, Vec3::Y, Vec3::Z, -Vec3::X, -Vec3::Y, -Vec3::Z] {
        if !near(&out, d, 1.0) {
            out.push(d);
        }
    }

    let golden = std::f64::consts::PI * (3.0 - 5f64.sqrt());
    for i in 0..FIBONACCI_POINTS {
        let z = 1.0 - 2.0 * (i as f64 + 0.5) / FIBONACCI_POINTS as f64;
        let r = (1.0 - z * z).max(0.0).sqrt();
        let phi = golden * i as f64;
        let d = Vec3::new(r * phi.cos(), r * phi.sin(), z);
        if !near(&out, d, 3.0) {
            out.push(d);
        }
    }
    out
}

fn rel_close(a: f64, b: f64, rel: f64, abs: f64) -> bool {
    (a - b).abs() <= rel * a.abs().max(b.abs()) + abs
}

/// Two poses with practically identical numbers (the six faces of a cube, the sides of a rod ...).
pub fn similar(a: &Metrics, b: &Metrics) -> bool {
    rel_close(a.contact_area, b.contact_area, 0.04, 0.05)
        && rel_close(a.height, b.height, 0.03, 0.05)
        && rel_close(a.overhang_area, b.overhang_area, 0.05, 0.5)
        && rel_close(a.support_share, b.support_share, 0.05, 1.0)
}

/// A pose worth showing next to the best one: not hopeless compared with it.
fn worth_offering(r: &Recommendation, best: f64) -> bool {
    r.metrics.verdict.level != Level::Fail || r.score >= 0.25 * best
}

/// Pick the cards: best first, at least DISTINCT_DEG apart. A first pass prefers poses with distinct
/// numbers that are still reasonable (at least 60% of the best score); a second pass fills up with the
/// next best poses (the equivalent faces of a symmetric part, say) up to n cards. Poses that are hopeless
/// next to the best one (a failing pose scoring under a quarter of it) are never offered, so a part with a
/// single good orientation gets a single card.
pub fn select_top(mut list: Vec<Recommendation>, n: usize) -> Vec<Recommendation> {
    list.sort_by(|a, b| a.cost.total_cmp(&b.cost));
    let cos_min = DISTINCT_DEG.to_radians().cos();
    let best = list.first().map_or(0.0, |r| r.score);
    let mut picked: Vec<Recommendation> = Vec::new();
    let mut rest: Vec<Recommendation> = Vec::new();
    for r in list {
        if picked.len() >= n {
            rest.push(r);
            continue;
        }
        let apart = picked.iter().all(|q| q.down.dot(r.down) < cos_min);
        let different = picked.iter().all(|q| !similar(&q.metrics, &r.metrics));
        if apart && different && r.score >= 0.6 * best {
            picked.push(r);
        } else {
            rest.push(r);
        }
    }
    for r in rest {
        if picked.len() >= n {
            break;
        }
        if worth_offering(&r, best) && picked.iter().all(|q| q.down.dot(r.down) < cos_min) {
            picked.push(r);
        }
    }
    picked.sort_by(|a, b| a.cost.total_cmp(&b.cost));
    picked
}

pub struct SearchJob {
    full: Rc<Prepared>,
    coarse: Option<Prepared>,
    params: Params,
    diag: f64,
    cands: Vec<Vec3>,
    rots: Vec<Mat3>,
    costs: Vec<f64>,
    refine: Vec<usize>,
    refined: Vec<Recommendation>,
    /// 0 = coarse pass, 1 = refine pass, 2 = done
    phase: u8,
    cursor: usize,
    done_units: u64,
    total_units: u64,
    result: Vec<Recommendation>,
}

impl SearchJob {
    pub fn new(full: Rc<Prepared>, params: Params) -> SearchJob {
        let n = full.tris.len();
        let mut job = SearchJob {
            diag: full.bounds.diag(),
            full,
            coarse: None,
            params,
            cands: Vec::new(),
            rots: Vec::new(),
            costs: Vec::new(),
            refine: Vec::new(),
            refined: Vec::new(),
            phase: 0,
            cursor: 0,
            done_units: 0,
            total_units: 1,
            result: Vec::new(),
        };
        if n == 0 {
            job.phase = 2;
            return job;
        }
        job.cands = candidates(&job.full);
        job.rots = job.cands.iter().map(|d| down_rotation(*d)).collect();
        job.coarse = if n > COARSE_ABOVE { Some(job.full.reduced(COARSE_TARGET)) } else { None };
        let cn = job.coarse.as_ref().map_or(n, |c| c.tris.len());
        job.total_units = (job.cands.len() * cn + REFINE_COUNT.min(job.cands.len()) * n * 3) as u64;
        job.costs.reserve(job.cands.len());
        job
    }

    pub fn is_done(&self) -> bool {
        self.phase >= 2
    }

    /// True when the first pass runs on a reduced copy of the mesh.
    pub fn is_reduced(&self) -> bool {
        self.coarse.is_some()
    }

    pub fn candidate_count(&self) -> usize {
        self.cands.len()
    }

    /// Work done so far, in the same units as the budget given to `step`.
    pub fn units_done(&self) -> u64 {
        self.done_units
    }

    /// 0..1, reaches 1 only when the job is done.
    pub fn progress(&self) -> f64 {
        if self.phase >= 2 {
            1.0
        } else {
            (self.done_units as f64 / self.total_units.max(1) as f64).min(0.999)
        }
    }

    pub fn result(&self) -> &[Recommendation] {
        &self.result
    }

    /// Do about `budget` units of work (one unit is one triangle looked at once) and report whether
    /// the job is finished. At least one candidate is processed per call.
    pub fn step(&mut self, budget: u64) -> bool {
        let n = self.full.tris.len() as u64;
        let mut spent = 0u64;
        loop {
            if self.phase >= 2 {
                return true;
            }
            if spent > 0 && spent >= budget {
                return false;
            }
            if self.phase == 0 {
                let src: &Prepared = self.coarse.as_ref().unwrap_or(&*self.full);
                let m = analyze(src, &self.rots[self.cursor], &self.params, None);
                let units = src.tris.len() as u64 + 1;
                self.costs.push(cost_of(&m, self.diag));
                self.cursor += 1;
                spent += units;
                self.done_units += units;
                if self.cursor >= self.cands.len() {
                    self.begin_refine();
                }
            } else {
                let idx = self.refine[self.cursor];
                let rec = evaluate(&self.full, &self.rots[idx], &self.params, REFINE_THIN_LEVELS);
                self.refined.push(rec);
                self.cursor += 1;
                spent += 3 * n;
                self.done_units += 3 * n;
                if self.cursor >= self.refine.len() {
                    self.result = select_top(std::mem::take(&mut self.refined), TOP_N);
                    self.phase = 2;
                }
            }
        }
    }

    fn begin_refine(&mut self) {
        let mut order: Vec<usize> = (0..self.cands.len()).collect();
        order.sort_by(|&a, &b| self.costs[a].total_cmp(&self.costs[b]).then(a.cmp(&b)));
        let cos_min = DISTINCT_DEG.to_radians().cos();
        let mut chosen: Vec<usize> = Vec::new();
        for i in order {
            if chosen.len() >= REFINE_COUNT {
                break;
            }
            if chosen.iter().all(|&j| self.cands[j].dot(self.cands[i]) < cos_min) {
                chosen.push(i);
            }
        }
        self.refine = chosen;
        self.cursor = 0;
        self.phase = 1;
    }

    /// Run to the end (tests and tools; the UI uses `step` with a small budget).
    pub fn run(&mut self) -> &[Recommendation] {
        while !self.step(u64::MAX / 4) {}
        &self.result
    }
}

/// Blocking convenience wrapper.
pub fn recommend(p: Rc<Prepared>, params: &Params) -> Vec<Recommendation> {
    let mut job = SearchJob::new(p, *params);
    job.run().to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Mesh;
    use crate::samples;

    fn prep(m: &Mesh) -> Rc<Prepared> {
        Rc::new(Prepared::new(m))
    }

    fn assert_distinct(recs: &[Recommendation]) {
        let c = DISTINCT_DEG.to_radians().cos();
        for i in 0..recs.len() {
            for j in 0..i {
                assert!(recs[i].down.dot(recs[j].down) < c, "cards {i} and {j} point the same way");
            }
        }
    }

    #[test]
    fn candidate_set_has_the_axes_the_large_faces_and_a_sphere_cloud() {
        let p = prep(&samples::cube());
        let c = candidates(&p);
        assert!(c.len() >= 380 && c.len() <= 410, "{}", c.len());
        for d in &c {
            assert!((d.len() - 1.0).abs() < 1e-9);
        }
        for ax in [Vec3::X, Vec3::Y, Vec3::Z, -Vec3::X, -Vec3::Y, -Vec3::Z] {
            assert!(c.iter().any(|d| d.dot(ax) > 0.9999));
        }
        // a part with a tilted large face gets exactly that face normal as a candidate
        let wedge = samples::extrude(&[(0.0, 0.0), (30.0, 0.0), (30.0, 5.0), (0.0, 20.0)], 10.0);
        let w = prep(&wedge);
        let slope = Vec3::new(-15.0, 0.0, 30.0).normalized().unwrap();
        let slope_n = w.normals.iter().copied().find(|n| n.dot(slope) > 0.999 || n.dot(Vec3::new(15.0, 0.0, 30.0)) > 0.999);
        assert!(slope_n.is_some() || w.normals.iter().any(|n| n.z.abs() < 0.99 && n.y.abs() < 0.01));
        let cw = candidates(&w);
        for n in w.normals.iter().filter(|n| n.y.abs() < 0.01 && n.z.abs() > 0.05 && n.z.abs() < 0.999) {
            assert!(cw.iter().any(|d| d.dot(*n) > 0.999), "slanted face {n:?} is not a candidate");
        }
        assert!(candidates(&Prepared::empty()).is_empty());
    }

    #[test]
    fn standing_rod_is_laid_down() {
        let p = prep(&samples::rod());
        let params = Params::default();
        let standing = evaluate(&p, &Mat3::IDENTITY, &params, REFINE_THIN_LEVELS);
        let recs = recommend(p.clone(), &params);
        assert_eq!(recs.len(), 3);
        let top = &recs[0];
        assert!(top.metrics.height < 3.5, "height {}", top.metrics.height);
        assert!(top.metrics.contact_area > 170.0, "contact {}", top.metrics.contact_area);
        assert_eq!(top.metrics.verdict.level, Level::Printable);
        assert!(top.score > 90.0 && standing.score < 50.0, "{} vs {}", top.score, standing.score);
        for w in recs.windows(2) {
            assert!(w[0].cost <= w[1].cost);
        }
        assert_distinct(&recs);
        // the recommended rotation really puts that direction on the bed
        let d = top.rot.mul_vec(top.down);
        assert!((d.z + 1.0).abs() < 1e-9);
    }

    #[test]
    fn r28_tip_pose_ranks_far_below_the_recommended_flat_top() {
        let p = prep(&samples::r28_like());
        let params = Params::default();
        let now = evaluate(&p, &Mat3::IDENTITY, &params, REFINE_THIN_LEVELS);
        assert_eq!(now.metrics.verdict.level, Level::Fail);
        assert!(now.score < 15.0, "tip pose scores {}", now.score);
        let recs = recommend(p.clone(), &params);
        // the part has exactly one sensible pose: no hopeless filler cards
        assert_eq!(recs.len(), 1, "{:?}", recs.iter().map(|r| (r.score, r.down)).collect::<Vec<_>>());
        let top = &recs[0];
        assert!(top.down.z > 0.99, "top pick should put the flat top down: {:?}", top.down);
        assert!(top.metrics.contact_area > 200.0, "{}", top.metrics.contact_area);
        assert!(top.metrics.contact_area > 1000.0 * now.metrics.contact_area);
        assert_eq!(top.metrics.verdict.level, Level::Printable, "{:?}", top.metrics.verdict);
        assert!(top.score > now.score + 40.0);
        // standing on the tip is not offered as a card
        assert!(recs.iter().all(|r| r.down.dot(-Vec3::Z) < 0.99));
        assert_distinct(&recs);
    }

    #[test]
    fn bracket_is_turned_onto_its_profile_face_and_plate_and_cube_stay_fine() {
        let params = Params::default();
        let b = recommend(prep(&samples::bracket()), &params);
        assert!(b[0].metrics.height < 21.0, "height {}", b[0].metrics.height);
        assert!((b[0].metrics.contact_area - 576.0).abs() < 1.0, "{}", b[0].metrics.contact_area);
        assert_eq!(b[0].metrics.verdict.level, Level::Printable);
        let pl = recommend(prep(&samples::plate()), &params);
        assert!(pl[0].metrics.height < 3.1 && pl[0].metrics.contact_area > 2300.0);
        let cu = recommend(prep(&samples::cube()), &params);
        assert_eq!(cu.len(), 3);
        assert!(cu[0].metrics.verdict.level == Level::Printable && (cu[0].metrics.contact_area - 400.0).abs() < 1e-6);
    }

    #[test]
    fn thin_wall_is_laid_flat() {
        let recs = recommend(prep(&samples::thin_wall()), &Params::default());
        let top = &recs[0];
        assert!(top.metrics.height < 0.4, "lying on the big face: {}", top.metrics.height);
        assert!(top.metrics.contact_area > 500.0);
    }

    #[test]
    fn big_meshes_are_searched_in_slices_on_a_reduced_copy() {
        // flat-bottomed dome of about 51k triangles
        let n = 160;
        let profile: Vec<(f64, f64)> = (0..=n)
            .map(|i| {
                let a = (i as f64 / n as f64) * 80f64.to_radians();
                (20.0 * a.cos(), 20.0 * a.sin())
            })
            .collect();
        let m = samples::lathe(&profile, 160);
        let p = prep(&m);
        assert!(p.tris.len() > COARSE_ABOVE, "{}", p.tris.len());
        let mut job = SearchJob::new(p.clone(), Params::default());
        assert!(job.is_reduced());
        assert!(job.candidate_count() > 380);
        let mut steps = 0usize;
        let mut last = 0.0;
        while !job.step(400_000) {
            steps += 1;
            let pr = job.progress();
            assert!(pr >= last && pr < 1.0, "progress {pr} after {last}");
            last = pr;
            assert!(steps < 100_000);
        }
        assert!(steps > 10, "only {steps} slices");
        assert!(job.is_done());
        assert_eq!(job.progress(), 1.0);
        let recs = job.result();
        assert!(!recs.is_empty() && recs.len() <= 3);
        // the exact numbers come from the full mesh, not the reduced copy
        assert!(recs[0].metrics.contact_area > 1200.0, "{}", recs[0].metrics.contact_area);
        assert!(recs[0].down.z < -0.99);
        assert_eq!(recs[0].metrics.verdict.level, Level::Printable);
        // a finished job keeps answering
        assert!(job.step(1));
    }

    #[test]
    fn degenerate_meshes_give_an_empty_but_finished_job() {
        let mut job = SearchJob::new(Rc::new(Prepared::empty()), Params::default());
        assert!(job.is_done() && job.step(10));
        assert!(job.result().is_empty());
        let nan = Mesh::new(vec![[Vec3::new(f64::NAN, 0.0, 0.0), Vec3::X, Vec3::Y]]);
        assert!(recommend(prep(&nan), &Params::default()).is_empty());
    }

    #[test]
    fn selection_prefers_distinct_good_poses_and_always_fills() {
        let mk = |down: Vec3, contact: f64, cost: f64| {
            let mut m = Metrics::invalid();
            m.valid = true;
            m.contact_area = contact;
            m.height = 10.0;
            Recommendation { down, rot: down_rotation(down), cost, score: score_of_cost(cost), metrics: m }
        };
        let list = vec![
            mk(Vec3::X, 100.0, 0.1),
            mk(-Vec3::X, 100.0, 0.1),
            mk(Vec3::Y, 50.0, 0.2),
            mk(Vec3::Z, 10.0, 3.0),
            mk(Vec3::new(1.0, 0.01, 0.0).normalized().unwrap(), 100.0, 0.1),
        ];
        let top = select_top(list, 3);
        assert_eq!(top.len(), 3);
        // X and Y first (distinct numbers), then a twin of X fills the last slot; the junk pose is not used
        assert!(top[0].down.dot(Vec3::X) > 0.99 || top[0].down.dot(-Vec3::X) > 0.99);
        assert!(top.iter().any(|r| r.down.dot(Vec3::Y) > 0.99));
        assert!(top.iter().all(|r| r.cost < 1.0));
        assert_distinct(&top);
    }

    #[test]
    fn cost_orders_the_obvious_cases() {
        let p = prep(&samples::rod());
        let params = Params::default();
        let diag = p.bounds.diag();
        let standing = analyze(&p, &Mat3::IDENTITY, &params, None);
        let lying = analyze(&p, &Mat3::rot_y(90.0), &params, None);
        assert!(cost_of(&lying, diag) < cost_of(&standing, diag));
        assert!(cost_of(&Metrics::invalid(), diag) > 50.0);
        assert!(score_of_cost(0.0) == 100.0 && score_of_cost(2.0) < 20.0);
    }
}
