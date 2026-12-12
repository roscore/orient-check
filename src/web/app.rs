//! Application state, analysis scheduling and the frame loop (wasm only).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use web_sys::HtmlCanvasElement;

use crate::analysis::{self, Metrics, Params, F_THIN};
use crate::camera::{self, Camera};
use crate::i18n::{self, Lang};
use crate::math::{down_rotation, Mat3, Vec3};
use crate::mesh::{Mesh, Prepared};
use crate::samples;
use crate::search::{self, Recommendation, SearchJob};
use crate::thin;

use super::dom;
use super::gl::{LineBatch, Renderer, Scene};

pub type Shared = Rc<RefCell<App>>;

/// Dirty bits: what the next frame has to refresh.
pub const D_ANALYSIS: u32 = 1;
pub const D_UI: u32 = 2;
pub const D_RECS: u32 = 4;
pub const D_FLAGS: u32 = 8;
pub const D_STATIC: u32 = 16;

pub const MAX_TRIANGLES: usize = 1_000_000;
/// Time slice of one frame given to the orientation search.
const FRAME_BUDGET_MS: f64 = 8.0;
/// Bed size when no model is loaded.
const DEFAULT_DIAG: f64 = 80.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Result,
    Orient,
    Settings,
}

impl Tab {
    pub fn key(self) -> &'static str {
        match self {
            Tab::Result => "result",
            Tab::Orient => "orient",
            Tab::Settings => "settings",
        }
    }

    pub fn from_key(s: &str) -> Option<Tab> {
        match s {
            "result" => Some(Tab::Result),
            "orient" => Some(Tab::Orient),
            "settings" => Some(Tab::Settings),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SearchState {
    Idle,
    /// Waiting for the debounce timer.
    Pending,
    Running,
    Done,
}

pub enum Label {
    Sample(String),
    File(String),
}

pub struct Model {
    pub label: Label,
    pub prep: Rc<Prepared>,
}

impl Model {
    pub fn display_name(&self, lang: Lang) -> String {
        match &self.label {
            Label::Sample(key) => {
                let k = format!("sample.{}", key);
                i18n::tr(lang, &k).to_string()
            }
            Label::File(name) => name.clone(),
        }
    }

    /// A file-name-safe stem for downloads.
    pub fn file_stem(&self) -> String {
        let raw = match &self.label {
            Label::Sample(key) => key.clone(),
            Label::File(name) => match name.rsplit_once('.') {
                Some((stem, _)) if !stem.is_empty() => stem.to_string(),
                _ => name.clone(),
            },
        };
        let clean: String = raw
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect();
        let clean = clean.trim_matches('_').to_string();
        if clean.is_empty() {
            "model".to_string()
        } else {
            clean.chars().take(48).collect()
        }
    }
}

/// An orientation pinned as "A" for comparison.
pub struct Pin {
    pub rot: Mat3,
    pub metrics: Metrics,
    pub cost: f64,
}

#[derive(Clone, Copy, Default)]
pub struct Layout {
    pub css_w: f64,
    pub css_h: f64,
    pub dpr: f64,
    pub mobile: bool,
    pub sheet_h: f64,
}

#[derive(Default)]
pub struct Pointers {
    /// Active pointers: (id, x, y) in CSS pixels.
    pub pts: Vec<(i32, f64, f64)>,
    pub down: (f64, f64),
    pub pan: bool,
    pub click_ok: bool,
    pub pinch_dist: f64,
    pub pinch_mid: (f64, f64),
}

pub struct App {
    pub(super) me: Weak<RefCell<App>>,
    pub(super) lang: Lang,
    pub(super) canvas: HtmlCanvasElement,
    pub(super) renderer: Option<Renderer>,
    pub(super) cam: Camera,
    pub(super) model: Option<Model>,
    pub(super) params: Params,
    /// Orientation before the fine sliders.
    pub(super) base: Mat3,
    /// Fine rotation about the world axes, degrees.
    pub(super) fine: [f64; 3],
    pub(super) rot: Mat3,
    /// Rotated bounding box (x, y, z extents).
    pub(super) ext: [f64; 3],
    pub(super) metrics: Option<Metrics>,
    pub(super) cur_cost: f64,
    pub(super) flags: Vec<u8>,
    pub(super) mask: i32,
    pub(super) job: Option<SearchJob>,
    pub(super) search_state: SearchState,
    pub(super) search_cands: usize,
    pub(super) recs: Vec<Recommendation>,
    /// Search speed in work units per millisecond (moving average).
    pub(super) rate: f64,
    pub(super) pin: Option<Pin>,
    pub(super) pin_stale: bool,
    pub(super) pick: bool,
    pub(super) dirty: u32,
    pub(super) raf_pending: bool,
    pub(super) thin_timer: Option<i32>,
    pub(super) search_timer: Option<i32>,
    pub(super) toast_timer: Option<i32>,
    pub(super) anim_until: f64,
    /// While the phone sheet is moving, keep the model fitted into the free part of the screen.
    pub(super) fit_until: f64,
    pub(super) lay: Layout,
    pub(super) ptr: Pointers,
    pub(super) lines: LineBatch,
    pub(super) tab: Tab,
    pub(super) sheet_open: bool,
    pub(super) menu_open: bool,
    /// Fit the view once the panel has its final size (after a model was loaded).
    pub(super) refit: bool,
}

/// Number of horizontal slices for the thin-wall approximation.
pub fn thin_levels(tris: usize) -> usize {
    if tris <= 50_000 {
        64
    } else {
        24
    }
}

/// The next 1-2-5 value at or above x.
pub fn nice_step(x: f64) -> f64 {
    if !(x.is_finite() && x > 0.0) {
        return 10.0;
    }
    let p = 10f64.powf(x.log10().floor());
    let m = x / p;
    let f = if m <= 1.0 {
        1.0
    } else if m <= 2.0 {
        2.0
    } else if m <= 5.0 {
        5.0
    } else {
        10.0
    };
    f * p
}

/// Options after the # in the address bar, such as sample=r28 and lang=en.
pub fn hash_options() -> HashMap<String, String> {
    let mut m = HashMap::new();
    if let Ok(h) = dom::window().location().hash() {
        for kv in h.trim_start_matches('#').split('&') {
            if let Some((k, v)) = kv.split_once('=') {
                m.insert(k.to_string(), v.to_string());
            }
        }
    }
    m
}

fn schedule(rc: Shared) {
    let again = rc.clone();
    dom::raf(move || {
        let done = match rc.try_borrow_mut() {
            Ok(mut a) => {
                a.raf_pending = false;
                a.frame();
                true
            }
            Err(_) => false,
        };
        if !done {
            schedule(again);
        }
    });
}

/// Initial setup once the page is ready: options from the address bar, renderer, translations, first frame.
pub fn boot(rc: &Shared) {
    let opts = hash_options();
    let Ok(mut a) = rc.try_borrow_mut() else { return };
    if let Some(l) = opts.get("lang").and_then(|s| Lang::from_code(s)) {
        a.lang = l;
    }
    if let Some(t) = opts.get("tab").and_then(|s| Tab::from_key(s)) {
        a.tab = t;
    }
    a.init_renderer();
    a.translate_static();
    a.measure();
    let tab = a.tab;
    a.set_tab(tab);
    a.sync_legend();
    a.sync_sliders();
    let open = opts.get("sheet").map_or(false, |s| s == "1");
    a.set_sheet(open);
    if let Some(key) = opts.get("sample") {
        a.load_sample(key);
    }
    a.dirty |= D_STATIC | D_UI | D_RECS;
    a.request_frame();
}

impl App {
    pub fn new(canvas: HtmlCanvasElement) -> Shared {
        let app = App {
            me: Weak::new(),
            lang: Lang::Ko,
            canvas,
            renderer: None,
            cam: Camera::default(),
            model: None,
            params: Params::default(),
            base: Mat3::IDENTITY,
            fine: [0.0; 3],
            rot: Mat3::IDENTITY,
            ext: [0.0; 3],
            metrics: None,
            cur_cost: 0.0,
            flags: Vec::new(),
            mask: 7,
            job: None,
            search_state: SearchState::Idle,
            search_cands: 0,
            recs: Vec::new(),
            rate: 15_000.0,
            pin: None,
            pin_stale: false,
            pick: false,
            dirty: D_STATIC | D_UI | D_RECS,
            raf_pending: false,
            thin_timer: None,
            search_timer: None,
            toast_timer: None,
            anim_until: 0.0,
            fit_until: 0.0,
            lay: Layout::default(),
            ptr: Pointers::default(),
            lines: LineBatch::default(),
            tab: Tab::Result,
            sheet_open: false,
            menu_open: false,
            refit: false,
        };
        let rc = Rc::new(RefCell::new(app));
        if let Ok(mut a) = rc.try_borrow_mut() {
            a.me = Rc::downgrade(&rc);
        }
        rc
    }

    /// Ask for one animation frame (no-op when one is already queued).
    pub(super) fn request_frame(&mut self) {
        if self.raf_pending {
            return;
        }
        if let Some(rc) = self.me.upgrade() {
            self.raf_pending = true;
            schedule(rc);
        }
    }

    pub(super) fn init_renderer(&mut self) {
        match Renderer::new(&self.canvas) {
            Ok(mut r) => {
                if let Some(model) = &self.model {
                    let _ = r.upload_mesh(&model.prep);
                    r.upload_flags(&self.flags);
                }
                self.renderer = Some(r);
            }
            Err(e) => {
                dom::log_error(&format!("WebGL2 is unavailable: {}", e));
                self.renderer = None;
                self.toast_key("err.webgl", "err");
            }
        }
    }

    pub(super) fn toast(&mut self, text: &str, kind: &str) {
        dom::set_text("toast", text);
        dom::set_class_name("toast", &format!("show {}", kind));
        if let Some(id) = self.toast_timer.take() {
            dom::clear_timeout(id);
        }
        let weak = self.me.clone();
        self.toast_timer = dom::set_timeout(3800, move || {
            if let Some(rc) = weak.upgrade() {
                if let Ok(mut a) = rc.try_borrow_mut() {
                    a.toast_timer = None;
                }
            }
            dom::set_class_name("toast", "");
        });
    }

    pub(super) fn hide_toast(&mut self) {
        if let Some(id) = self.toast_timer.take() {
            dom::clear_timeout(id);
        }
        dom::set_class_name("toast", "");
    }

    pub(super) fn toast_key(&mut self, key: &str, kind: &str) {
        let text = i18n::tr(self.lang, key).to_string();
        self.toast(&text, kind);
    }

    /// Translate everything that is static in index.html.
    pub(super) fn translate_static(&self) {
        let lang = self.lang;
        for el in dom::query_all("[data-i18n]") {
            if let Some(key) = el.get_attribute("data-i18n") {
                el.set_text_content(Some(i18n::tr(lang, &key)));
            }
        }
        for el in dom::query_all("[data-i18n-title]") {
            if let Some(key) = el.get_attribute("data-i18n-title") {
                let _ = el.set_attribute("title", i18n::tr(lang, &key));
            }
        }
        if let Some(root) = dom::document().document_element() {
            let _ = root.set_attribute("lang", lang.code());
        }
        dom::set_text("btn-lang", if lang == Lang::Ko { "EN" } else { "한" });
        dom::document().set_title(&format!("orient-check · {}", i18n::tr(lang, "brand.sub")));
    }

    /// Read the layout: canvas backing size, panel/sheet geometry and the camera insets that keep the
    /// model in the part of the canvas that is not covered.
    pub(super) fn measure(&mut self) {
        let win = dom::window();
        let dpr = win.device_pixel_ratio();
        let dpr = if dpr.is_finite() { dpr.clamp(1.0, 2.0) } else { 1.0 };
        let cw = (self.canvas.client_width() as f64).max(1.0);
        let ch = (self.canvas.client_height() as f64).max(1.0);
        let (pw, ph) = ((cw * dpr).round().max(1.0) as u32, (ch * dpr).round().max(1.0) as u32);
        if self.canvas.width() != pw {
            self.canvas.set_width(pw);
        }
        if self.canvas.height() != ph {
            self.canvas.set_height(ph);
        }
        let inner_w = win.inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(cw);
        let mobile = inner_w <= 760.0;
        let (_, _, panel_w, panel_h) = dom::rect_of("panel");
        let (_, _, _, top_h) = dom::rect_of("top");
        let (_, _, _, legend_h) = dom::rect_of("legend");
        let (panel_w, sheet_h) = if mobile { (0.0, panel_h) } else { (panel_w, 0.0) };
        // On a phone the legend spans the width above the sheet, so the model has to stay clear of it too.
        let bottom = if mobile { sheet_h + legend_h + 22.0 } else { 0.0 };
        if (sheet_h - self.lay.sheet_h).abs() > 0.4 || self.lay.css_h == 0.0 {
            dom::root_var("--sheet-h", &format!("{}px", sheet_h.round()));
        }
        let flipped = self.lay.css_w > 0.0 && self.lay.mobile != mobile;
        self.lay = Layout { css_w: cw, css_h: ch, dpr, mobile, sheet_h };
        self.cam.set_insets(cw, ch, 0.0, top_h, panel_w, bottom);
        if flipped {
            self.refit = true;
        }
    }

    // --- orientation -----------------------------------------------------------------------

    pub(super) fn recompute_rot(&mut self) {
        let f = Mat3::rot_x(self.fine[0]).mul_mat(&Mat3::rot_y(self.fine[1])).mul_mat(&Mat3::rot_z(self.fine[2]));
        self.rot = f.mul_mat(&self.base).orthonormalized();
    }

    pub(super) fn sync_sliders(&self) {
        for (i, ax) in ["x", "y", "z"].iter().enumerate() {
            dom::set_input_value(&format!("rng-{}", ax), &format!("{}", self.fine[i]));
            dom::set_text(&format!("out-{}", ax), &deg_text(self.fine[i]));
        }
    }

    pub(super) fn fit_view(&mut self) {
        let size = Vec3::new(self.ext[0], self.ext[1], self.ext[2]);
        if size.is_finite() && size.len() > 0.0 {
            let aspect = self.lay.css_w / self.lay.css_h.max(1.0);
            self.cam.fit(size, aspect);
        }
    }

    /// Put the model in a new base orientation (fine sliders reset) and re-evaluate everything.
    pub(super) fn apply_base(&mut self, base: Mat3) {
        self.base = base;
        self.fine = [0.0; 3];
        self.sync_sliders();
        self.recompute_rot();
        self.reanalyze(false);
        self.fit_view();
        self.schedule_thin(30);
        self.dirty |= D_UI | D_RECS | D_FLAGS;
        self.request_frame();
    }

    /// Rotate by 90 degrees about a world axis (0 = X, 1 = Y, 2 = Z).
    pub(super) fn rotate_world(&mut self, axis: usize, sign: f64) {
        if self.model.is_none() {
            return;
        }
        let d = 90.0 * sign;
        let r = match axis {
            0 => Mat3::rot_x(d),
            1 => Mat3::rot_y(d),
            _ => Mat3::rot_z(d),
        };
        let nb = r.mul_mat(&self.rot).orthonormalized();
        self.apply_base(nb);
    }

    pub(super) fn set_fine(&mut self, axis: usize, deg: f64) {
        if self.model.is_none() || axis > 2 || !deg.is_finite() {
            return;
        }
        self.fine[axis] = deg.clamp(-45.0, 45.0);
        dom::set_text(&format!("out-{}", ["x", "y", "z"][axis]), &deg_text(self.fine[axis]));
        self.recompute_rot();
        self.dirty |= D_ANALYSIS;
        self.schedule_thin(if self.big() { 220 } else { 70 });
        self.request_frame();
    }

    pub(super) fn reset_orientation(&mut self) {
        if self.model.is_some() {
            self.apply_base(Mat3::IDENTITY);
        }
    }

    pub(super) fn apply_rec(&mut self, i: usize) {
        let Some(r) = self.recs.get(i) else { return };
        let base = r.rot.clone();
        self.apply_base(base);
        let msg = i18n::trf(self.lang, "msg.applied", &[("n", &(i + 1).to_string())]);
        self.toast(&msg, "ok");
    }

    pub(super) fn apply_pin(&mut self) {
        let Some(p) = &self.pin else { return };
        let base = p.rot.clone();
        self.apply_base(base);
    }

    pub(super) fn big(&self) -> bool {
        self.model.as_ref().map_or(false, |m| m.prep.tris.len() > 100_000)
    }

    // --- analysis --------------------------------------------------------------------------

    /// Recompute the metrics of the current orientation. With keep_thin the previous thin-wall result is
    /// kept until the debounced pass replaces it (no flicker while a slider moves).
    pub(super) fn reanalyze(&mut self, keep_thin: bool) {
        let Some(model) = &self.model else { return };
        let prep = model.prep.clone();
        let n = prep.tris.len();
        if self.flags.len() != n {
            self.flags = vec![0u8; n];
        }
        let saved = if keep_thin {
            let bits: Vec<u8> = self.flags.iter().map(|f| f & F_THIN).collect();
            Some((bits, self.metrics.as_ref().and_then(|m| m.thin)))
        } else {
            None
        };
        let mut m = analysis::analyze(&prep, &self.rot, &self.params, Some(&mut self.flags));
        if let Some((bits, thin_summary)) = saved {
            for (f, b) in self.flags.iter_mut().zip(bits.iter()) {
                *f |= *b;
            }
            if let Some(t) = thin_summary {
                m.set_thin(t);
            }
        }
        self.ext = analysis::rotated_extents(&prep, &self.rot);
        self.cur_cost = search::cost_of(&m, prep.bounds.diag());
        self.metrics = Some(m);
        self.dirty |= D_UI | D_FLAGS;
    }

    pub(super) fn schedule_thin(&mut self, delay_ms: i32) {
        if let Some(id) = self.thin_timer.take() {
            dom::clear_timeout(id);
        }
        let weak = self.me.clone();
        self.thin_timer = dom::set_timeout(delay_ms, move || {
            if let Some(rc) = weak.upgrade() {
                if let Ok(mut a) = rc.try_borrow_mut() {
                    a.thin_timer = None;
                    a.run_thin();
                    a.request_frame();
                }
            }
        });
    }

    /// The thin-wall pass (slicing and ray casts) for the current orientation, and for the pinned one if stale.
    pub(super) fn run_thin(&mut self) {
        let Some(model) = &self.model else { return };
        let prep = model.prep.clone();
        let levels = thin_levels(prep.tris.len());
        if self.flags.len() == prep.tris.len() {
            for f in self.flags.iter_mut() {
                *f &= !F_THIN;
            }
        }
        let summary = thin::analyze_thin(&prep, &self.rot, self.params.nozzle, levels, Some(&mut self.flags));
        if let Some(m) = self.metrics.as_mut() {
            m.set_thin(summary);
            self.cur_cost = search::cost_of(m, prep.bounds.diag());
        }
        if self.pin_stale {
            if let Some(p) = self.pin.as_mut() {
                p.metrics = analysis::analyze_full(&prep, &p.rot, &self.params, levels, None);
                p.cost = search::cost_of(&p.metrics, prep.bounds.diag());
            }
            self.pin_stale = false;
        }
        self.dirty |= D_UI | D_FLAGS | D_RECS;
    }

    /// The search result that clearly beats the current orientation, if any.
    pub(super) fn better_rec(&self) -> Option<usize> {
        let m = self.metrics.as_ref()?;
        let r = self.recs.first()?;
        if !m.valid {
            return None;
        }
        if r.metrics.verdict.level < m.verdict.level || r.cost + 0.12 < self.cur_cost {
            Some(0)
        } else {
            None
        }
    }

    // --- pin / compare ---------------------------------------------------------------------

    pub(super) fn pin_current(&mut self) {
        let Some(model) = &self.model else { return };
        let prep = model.prep.clone();
        let levels = thin_levels(prep.tris.len());
        let metrics = analysis::analyze_full(&prep, &self.rot, &self.params, levels, None);
        let cost = search::cost_of(&metrics, prep.bounds.diag());
        self.pin = Some(Pin { rot: self.rot.clone(), metrics, cost });
        self.pin_stale = false;
        self.toast_key("msg.pinned", "ok");
        self.dirty |= D_UI;
        self.request_frame();
    }

    pub(super) fn unpin(&mut self) {
        self.pin = None;
        self.pin_stale = false;
        self.dirty |= D_UI;
        self.request_frame();
    }

    // --- search ----------------------------------------------------------------------------

    /// (Re)start the orientation search; with a delay the old result is dropped right away.
    pub(super) fn start_search(&mut self, delay_ms: i32) {
        if let Some(id) = self.search_timer.take() {
            dom::clear_timeout(id);
        }
        self.job = None;
        self.recs.clear();
        if self.model.is_none() {
            self.search_state = SearchState::Idle;
            return;
        }
        self.search_state = SearchState::Pending;
        self.dirty |= D_RECS | D_UI;
        if delay_ms <= 0 {
            self.begin_search();
        } else {
            let weak = self.me.clone();
            self.search_timer = dom::set_timeout(delay_ms, move || {
                if let Some(rc) = weak.upgrade() {
                    if let Ok(mut a) = rc.try_borrow_mut() {
                        a.search_timer = None;
                        a.begin_search();
                        a.request_frame();
                    }
                }
            });
        }
        self.request_frame();
    }

    fn begin_search(&mut self) {
        let Some(model) = &self.model else { return };
        self.job = Some(SearchJob::new(model.prep.clone(), self.params));
        self.search_state = SearchState::Running;
        self.dirty |= D_RECS;
    }

    /// Spend a slice of the frame on the search.
    fn step_search(&mut self) {
        let Some(job) = self.job.as_mut() else { return };
        let t0 = dom::now();
        let before = job.units_done();
        let budget = (self.rate * FRAME_BUDGET_MS).clamp(20_000.0, 4_000_000.0) as u64;
        let finished = job.step(budget);
        let dt = (dom::now() - t0).max(0.05);
        let did = job.units_done().saturating_sub(before) as f64;
        if did > 0.0 {
            self.rate = (self.rate * 0.6 + (did / dt) * 0.4).clamp(2_000.0, 500_000.0);
        }
        if finished {
            let recs = job.result().to_vec();
            let cands = job.candidate_count();
            self.job = None;
            self.recs = recs;
            self.search_cands = cands;
            self.search_state = SearchState::Done;
            self.dirty |= D_RECS | D_UI;
        } else {
            self.update_search_bar();
        }
    }

    // --- loading ---------------------------------------------------------------------------

    pub(super) fn load_bytes(&mut self, name: &str, bytes: &[u8]) {
        match crate::import::load(bytes) {
            Ok(mesh) => {
                self.hide_toast();
                self.set_mesh(Label::File(name.to_string()), &mesh);
            }
            Err(e) => {
                dom::log_error(&format!("import failed: {}", e));
                let key = match e.kind {
                    crate::import::Kind::Stl => "err.stl",
                    crate::import::Kind::ThreeMf => "err.3mf",
                };
                self.toast_key(key, "err");
            }
        }
    }

    pub(super) fn load_sample(&mut self, key: &str) {
        match samples::by_key(key) {
            Some(mesh) => self.set_mesh(Label::Sample(key.to_string()), &mesh),
            None => self.toast_key("err.load", "err"),
        }
    }

    pub(super) fn set_mesh(&mut self, label: Label, mesh: &Mesh) {
        if mesh.len() > MAX_TRIANGLES {
            let msg = i18n::trf(self.lang, "err.big", &[("n", &i18n::count(MAX_TRIANGLES))]);
            self.toast(&msg, "err");
            return;
        }
        let prep = Prepared::new(mesh);
        if prep.tris.is_empty() {
            self.toast_key("err.empty", "err");
            return;
        }
        if let Some(r) = self.renderer.as_mut() {
            if r.upload_mesh(&prep).is_err() {
                self.toast_key("err.load", "err");
                return;
            }
        }
        let n = prep.tris.len();
        self.model = Some(Model { label, prep: Rc::new(prep) });
        self.base = Mat3::IDENTITY;
        self.fine = [0.0; 3];
        self.rot = Mat3::IDENTITY;
        self.pin = None;
        self.pin_stale = false;
        self.recs.clear();
        self.job = None;
        self.flags = vec![0u8; n];
        self.metrics = None;
        self.set_pick(false);
        self.sync_sliders();
        dom::set_body_class("empty", false);
        dom::remove_attr("btn-png", "disabled");
        // The panel only gets its size once the page left the empty state.
        self.measure();
        self.reanalyze(false);
        self.cam = Camera { shift: self.cam.shift, free: self.cam.free, ..Camera::default() };
        self.fit_view();
        self.refit = true;
        self.schedule_thin(20);
        self.start_search(0);
        self.dirty |= D_UI | D_RECS | D_FLAGS;
        self.request_frame();
    }

    // --- face picking ----------------------------------------------------------------------

    pub(super) fn set_pick(&mut self, on: bool) {
        self.pick = on && self.model.is_some() && self.renderer.is_some();
        dom::set_class_on("btn-pick", "on", self.pick);
        dom::set_body_class("picking", self.pick);
        dom::set_hidden("pickhint", !self.pick);
    }

    /// Lay the face under the pointer (CSS pixels) on the bed.
    pub(super) fn pick_at(&mut self, x: f64, y: f64) {
        let (prep, lift) = match (&self.model, &self.metrics) {
            (Some(model), Some(m)) if m.valid => (model.prep.clone(), m.lift),
            _ => return,
        };
        let nx = x / self.lay.css_w.max(1.0) * 2.0 - 1.0;
        let ny = 1.0 - y / self.lay.css_h.max(1.0) * 2.0;
        let aspect = self.lay.css_w / self.lay.css_h.max(1.0);
        let (o, d) = self.cam.ray(nx, ny, aspect);
        let rt = self.rot.transpose();
        let o_u = rt.mul_vec(o - Vec3::new(0.0, 0.0, lift));
        let d_u = rt.mul_vec(d);
        let c = prep.bounds.center();
        let hit = prep.raycast(o_u + c, d_u).and_then(|(tri, _)| prep.normals.get(tri).copied());
        match hit {
            Some(normal) => {
                self.set_pick(false);
                self.apply_base(down_rotation(normal));
                self.toast_key("msg.facedown", "ok");
            }
            None => self.toast_key("msg.nohit", "info"),
        }
    }

    // --- frame -----------------------------------------------------------------------------

    pub(super) fn frame(&mut self) {
        self.measure();
        if self.dirty & D_STATIC != 0 {
            self.dirty &= !D_STATIC;
            self.translate_static();
        }
        if self.dirty & D_ANALYSIS != 0 {
            self.dirty &= !D_ANALYSIS;
            self.reanalyze(true);
        }
        self.step_search();
        let ui_changed = self.dirty & (D_UI | D_RECS) != 0;
        if self.dirty & D_UI != 0 {
            self.dirty &= !D_UI;
            self.refresh_ui();
        }
        if self.dirty & D_RECS != 0 {
            self.dirty &= !D_RECS;
            self.refresh_recs();
        }
        if self.dirty & D_FLAGS != 0 {
            self.dirty &= !D_FLAGS;
            if let Some(r) = &self.renderer {
                r.upload_flags(&self.flags);
            }
        }
        if ui_changed {
            // The panel may have changed its height (phone sheet), so measure again before drawing.
            self.measure();
        }
        if self.refit || dom::now() < self.fit_until {
            self.refit = false;
            self.fit_view();
        }
        self.render();
        if self.job.is_some() || self.dirty != 0 || dom::now() < self.anim_until {
            self.request_frame();
        }
    }

    pub(super) fn render(&mut self) {
        let (w, h) = (self.canvas.width() as i32, self.canvas.height() as i32);
        let cam = self.cam;
        let line_px = (2.0 * self.lay.dpr) as f32;
        self.draw(&cam, w, h, line_px);
    }

    /// Draw the scene with an explicit camera and target size (used for the screen and for PNG export).
    pub(super) fn draw(&mut self, cam: &Camera, w: i32, h: i32, line_px: f32) {
        if self.renderer.is_none() || w <= 0 || h <= 0 {
            return;
        }
        let aspect = w as f64 / h as f64;
        let wpp = 2.0 * cam.dist * (cam.fov * 0.5).tan() / h as f64;
        self.build_lines(wpp);
        let diag = self.model.as_ref().map_or(DEFAULT_DIAG, |m| m.prep.bounds.diag().max(1e-3));
        let major = nice_step(diag / 5.0);
        let (model_m, rot3, draw_mesh) = match (&self.model, &self.metrics) {
            (Some(_), Some(m)) if m.valid => (camera::model_matrix(&self.rot, m.lift), camera::rot3(&self.rot), true),
            _ => ([0.0f32; 16], [0.0f32; 9], false),
        };
        let eye = cam.eye();
        let scene = Scene {
            width: w,
            height: h,
            vp: cam.view_proj(aspect),
            model: model_m,
            rot3,
            eye: [eye.x as f32, eye.y as f32, eye.z as f32],
            mask: self.mask,
            draw_mesh,
            bed_half: (diag * 1.6).max(major * 6.0) as f32,
            bed_major: major as f32,
            lines: &self.lines,
            line_px,
        };
        if let Some(r) = &self.renderer {
            r.render(&scene);
        }
    }

    /// Overlay lines: the contact footprint, a ring where the contact is tiny and the centre-of-mass marker.
    fn build_lines(&mut self, wpp: f64) {
        self.lines.clear();
        let Some(m) = &self.metrics else { return };
        if !m.valid || self.model.is_none() {
            return;
        }
        let green = [0.30f32, 0.95, 0.60, 1.0];
        let red = [1.0f32, 0.35, 0.35, 1.0];
        if m.hull.len() >= 2 {
            let pts: Vec<Vec3> = m.hull.iter().map(|p| Vec3::new(p[0], p[1], 0.0)).collect();
            self.lines.poly(&pts, pts.len() >= 3, [0.30, 0.95, 0.60, 0.9]);
            let n = pts.len() as f64;
            let cx = pts.iter().map(|p| p.x).sum::<f64>() / n;
            let cy = pts.iter().map(|p| p.y).sum::<f64>() / n;
            let eq_r = (m.contact_area / std::f64::consts::PI).sqrt();
            if m.contact_tris > 0 && eq_r < 5.0 * wpp {
                self.lines.ring(Vec3::new(cx, cy, 0.0), (7.0 * wpp).max(eq_r), green, 28);
            }
        }
        let c = m.com;
        if c.is_finite() {
            let col = if m.com_inside { green } else { red };
            let s = 6.0 * wpp;
            self.lines.seg(Vec3::new(c.x - s, c.y, c.z), Vec3::new(c.x + s, c.y, c.z), col);
            self.lines.seg(Vec3::new(c.x, c.y - s, c.z), Vec3::new(c.x, c.y + s, c.z), col);
            self.lines.seg(Vec3::new(c.x, c.y, c.z - s), Vec3::new(c.x, c.y, c.z + s), col);
            self.lines.seg(Vec3::new(c.x, c.y, c.z), Vec3::new(c.x, c.y, 0.0), [col[0], col[1], col[2], 0.55]);
            self.lines.ring(Vec3::new(c.x, c.y, 0.0), 5.0 * wpp, col, 20);
        }
    }
}

/// A rotation angle for the slider read-outs.
pub fn deg_text(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 {
        format!("{}°", v.round() as i64)
    } else {
        format!("{:.1}°", v)
    }
}
