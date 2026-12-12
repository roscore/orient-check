//! Event wiring (wasm only): buttons, sliders, file input, drag and drop and the canvas pointer controls.

use std::cell::Cell;
use std::rc::Rc;

use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{DragEvent, Element, Event, EventTarget, KeyboardEvent, PointerEvent, WheelEvent};

use crate::i18n;

use super::app::{App, Shared, Tab, D_ANALYSIS, D_FLAGS, D_RECS, D_STATIC, D_UI};
use super::dom;

/// Files larger than this are refused before they are read into memory.
const MAX_FILE_BYTES: f64 = 256.0 * 1024.0 * 1024.0;
/// A press that moves less than this (CSS pixels) still counts as a click.
const CLICK_SLOP: f64 = 6.0;

/// Run f on the app (unless it is busy) and make sure a frame follows.
fn with(app: &Shared, f: impl FnOnce(&mut App)) {
    if let Ok(mut a) = app.try_borrow_mut() {
        f(&mut a);
        a.request_frame();
    }
}

fn closest(ev: &Event, selector: &str) -> Option<Element> {
    let target = ev.target()?.dyn_into::<Element>().ok()?;
    target.closest(selector).ok().flatten()
}

fn attr_f64(el: &Element, name: &str) -> Option<f64> {
    el.get_attribute(name).and_then(|s| s.parse::<f64>().ok()).filter(|v| v.is_finite())
}

/// Read a file chosen by the user and hand its bytes to the app.
pub fn load_file(app: &Shared, file: web_sys::File) {
    if file.size() > MAX_FILE_BYTES {
        with(app, |a| {
            let msg = i18n::trf(a.lang, "err.big", &[("n", &i18n::count(super::app::MAX_TRIANGLES))]);
            a.toast(&msg, "err");
        });
        return;
    }
    with(app, |a| a.toast_key("msg.reading", "info"));
    let name = file.name();
    let (ok_app, err_app) = (app.clone(), app.clone());
    let on_ok = Closure::once(move |buf: JsValue| {
        let bytes = js_sys::Uint8Array::new(&buf).to_vec();
        with(&ok_app, |a| a.load_bytes(&name, &bytes));
    });
    let on_err = Closure::once(move |_e: JsValue| {
        with(&err_app, |a| a.toast_key("err.load", "err"));
    });
    let _ = file.array_buffer().then2(&on_ok, &on_err);
    on_ok.forget();
    on_err.forget();
}

fn open_file_dialog() {
    if let Some(input) = dom::html_by_id("file") {
        input.click();
    }
}

fn set_menu(a: &mut App, open: bool) {
    a.menu_open = open;
    dom::set_hidden("menu-samples", !open);
    dom::set_attr("btn-samples", "aria-expanded", if open { "true" } else { "false" });
}

impl App {
    /// Change an analysis parameter: re-analyse, refresh the thin-wall pass and restart the search.
    fn params_changed(&mut self, thin_too: bool) {
        self.pin_stale = self.pin.is_some();
        self.dirty |= D_ANALYSIS | D_UI;
        if thin_too || self.pin_stale {
            self.schedule_thin(if self.big() { 200 } else { 60 });
        }
        self.start_search(if self.big() { 450 } else { 250 });
    }

    fn set_tol(&mut self, v: f64) {
        self.params.tol = v.clamp(0.005, 1.0);
        dom::set_text("out-tol", &format!("{:.2} mm", self.params.tol));
        self.params_changed(false);
    }

    fn set_overhang(&mut self, v: f64) {
        self.params.overhang_deg = v.clamp(1.0, 89.0);
        dom::set_text("out-oh", &format!("{}°", self.params.overhang_deg.round() as i64));
        self.params_changed(false);
    }

    fn set_nozzle(&mut self, v: f64) {
        if !(v > 0.0 && v.is_finite()) || (v - self.params.nozzle).abs() < 1e-9 {
            return;
        }
        self.params.nozzle = v;
        for el in dom::query_all("[data-nozzle]") {
            let on = attr_f64(&el, "data-nozzle").map_or(false, |x| (x - v).abs() < 1e-9);
            let _ = el.class_list().toggle_with_force("on", on);
        }
        self.params_changed(true);
    }
}

pub fn wire(app: &Shared) {
    wire_clicks(app);
    wire_inputs(app);
    wire_files(app);
    wire_keys_and_window(app);
    wire_canvas(app);
}

fn wire_clicks(app: &Shared) {
    let doc: EventTarget = dom::document().into();
    let rc = app.clone();
    dom::on(&doc, "click", move |ev: Event| {
        // Clicks outside the sample menu close it.
        let inside_menu = closest(&ev, ".menu-wrap").is_some();
        if !inside_menu {
            with(&rc, |a| {
                if a.menu_open {
                    set_menu(a, false);
                }
            });
        }
        if let Some(el) = closest(&ev, "[data-sample]") {
            if let Some(key) = el.get_attribute("data-sample") {
                with(&rc, |a| {
                    set_menu(a, false);
                    a.load_sample(&key);
                });
            }
            return;
        }
        if let Some(el) = closest(&ev, "[data-rot]") {
            let code = el.get_attribute("data-rot").unwrap_or_default();
            let axis = match code.chars().next() {
                Some('x') => 0,
                Some('y') => 1,
                _ => 2,
            };
            let sign = if code.ends_with('-') { -1.0 } else { 1.0 };
            with(&rc, |a| a.rotate_world(axis, sign));
            return;
        }
        if let Some(el) = closest(&ev, "[data-rec]") {
            if let Some(i) = el.get_attribute("data-rec").and_then(|s| s.parse::<usize>().ok()) {
                with(&rc, |a| a.apply_rec(i));
            }
            return;
        }
        if let Some(el) = closest(&ev, "[data-tab]") {
            if let Some(tab) = el.get_attribute("data-tab").and_then(|s| Tab::from_key(&s)) {
                with(&rc, |a| a.set_tab(tab));
            }
            return;
        }
        if let Some(el) = closest(&ev, "[data-ov]") {
            let bit = el.get_attribute("data-ov").and_then(|s| s.parse::<i32>().ok()).unwrap_or(0);
            with(&rc, |a| {
                a.mask ^= bit;
                a.sync_legend();
            });
            return;
        }
        if let Some(el) = closest(&ev, "[data-nozzle]") {
            if let Some(v) = attr_f64(&el, "data-nozzle") {
                with(&rc, |a| a.set_nozzle(v));
            }
            return;
        }
        let Some(btn) = closest(&ev, "button") else { return };
        match btn.id().as_str() {
            "btn-open" | "btn-open2" => open_file_dialog(),
            "btn-samples" => with(&rc, |a| {
                let open = !a.menu_open;
                set_menu(a, open);
            }),
            "btn-png" => with(&rc, |a| a.export_png()),
            "btn-lang" => with(&rc, |a| {
                a.lang = a.lang.other();
                a.dirty |= D_STATIC | D_UI | D_RECS;
            }),
            "btn-pin" => with(&rc, |a| a.pin_current()),
            "btn-apply-a" => with(&rc, |a| a.apply_pin()),
            "btn-unpin" => with(&rc, |a| a.unpin()),
            "btn-pick" => with(&rc, |a| {
                let on = !a.pick;
                a.set_pick(on);
                if on && a.lay.mobile {
                    a.set_sheet(false);
                }
            }),
            "btn-reset" => with(&rc, |a| a.reset_orientation()),
            "btn-fit" => with(&rc, |a| {
                a.fit_view();
                a.dirty |= D_UI;
            }),
            "v-apply" => with(&rc, |a| a.apply_rec(0)),
            "sheet-handle" => with(&rc, |a| {
                let open = !a.sheet_open;
                a.set_sheet(open);
            }),
            _ => {}
        }
    });
}

fn wire_inputs(app: &Shared) {
    let doc: EventTarget = dom::document().into();
    let rc = app.clone();
    dom::on(&doc, "input", move |ev: Event| {
        let Some(target) = ev.target().and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok()) else { return };
        let v = target.value().parse::<f64>().unwrap_or(f64::NAN);
        if !v.is_finite() {
            return;
        }
        match target.id().as_str() {
            "rng-x" => with(&rc, |a| a.set_fine(0, v)),
            "rng-y" => with(&rc, |a| a.set_fine(1, v)),
            "rng-z" => with(&rc, |a| a.set_fine(2, v)),
            "rng-tol" => with(&rc, |a| a.set_tol(v)),
            "rng-oh" => with(&rc, |a| a.set_overhang(v)),
            _ => {}
        }
    });
}

fn wire_files(app: &Shared) {
    // The file chooser.
    if let Some(input) = dom::by_id("file") {
        let target: EventTarget = input.clone().into();
        let rc = app.clone();
        dom::on(&target, "change", move |_e: Event| {
            let Some(input) = dom::by_id("file").and_then(|e| e.dyn_into::<web_sys::HtmlInputElement>().ok()) else { return };
            let file = input.files().and_then(|l| l.item(0));
            input.set_value("");
            if let Some(f) = file {
                load_file(&rc, f);
            }
        });
    }

    // Drag and drop anywhere on the page.
    let win: EventTarget = dom::window().into();
    let depth = Rc::new(Cell::new(0i32));
    {
        let depth = depth.clone();
        dom::on(&win, "dragenter", move |e: DragEvent| {
            e.prevent_default();
            depth.set(depth.get() + 1);
            dom::set_body_class("dragging", true);
        });
    }
    dom::on(&win, "dragover", move |e: DragEvent| {
        e.prevent_default();
        if let Some(dt) = e.data_transfer() {
            dt.set_drop_effect("copy");
        }
    });
    {
        let depth = depth.clone();
        dom::on(&win, "dragleave", move |_e: DragEvent| {
            depth.set((depth.get() - 1).max(0));
            if depth.get() == 0 {
                dom::set_body_class("dragging", false);
            }
        });
    }
    let rc = app.clone();
    dom::on(&win, "drop", move |e: DragEvent| {
        e.prevent_default();
        depth.set(0);
        dom::set_body_class("dragging", false);
        let file = e.data_transfer().and_then(|dt| dt.files()).and_then(|l| l.item(0));
        match file {
            Some(f) => load_file(&rc, f),
            None => with(&rc, |a| a.toast_key("err.nofile", "err")),
        }
    });
}

fn wire_keys_and_window(app: &Shared) {
    let doc: EventTarget = dom::document().into();
    let rc = app.clone();
    dom::on(&doc, "keydown", move |e: KeyboardEvent| {
        if e.key() == "Escape" {
            with(&rc, |a| {
                if a.pick {
                    a.set_pick(false);
                }
                if a.menu_open {
                    set_menu(a, false);
                }
            });
        }
    });
    let win: EventTarget = dom::window().into();
    let rc = app.clone();
    dom::on(&win, "resize", move |_e: Event| {
        with(&rc, |a| {
            a.anim_until = dom::now() + 250.0;
        });
    });
}

fn local_xy(canvas: &web_sys::HtmlCanvasElement, e: &PointerEvent) -> (f64, f64) {
    let r = canvas.get_bounding_client_rect();
    (e.client_x() as f64 - r.left(), e.client_y() as f64 - r.top())
}

fn wire_canvas(app: &Shared) {
    let canvas = match app.try_borrow() {
        Ok(a) => a.canvas.clone(),
        Err(_) => return,
    };
    let target: EventTarget = canvas.clone().into();

    // Press: one pointer orbits (or pans with the right/middle button or shift), two pointers pinch.
    let (rc, cv) = (app.clone(), canvas.clone());
    dom::on(&target, "pointerdown", move |e: PointerEvent| {
        let (x, y) = local_xy(&cv, &e);
        let id = e.pointer_id();
        let _ = cv.set_pointer_capture(id);
        with(&rc, |a| {
            a.ptr.pts.retain(|p| p.0 != id);
            a.ptr.pts.push((id, x, y));
            match a.ptr.pts.len() {
                1 => {
                    a.ptr.down = (x, y);
                    a.ptr.click_ok = e.button() == 0;
                    a.ptr.pan = e.button() == 1 || e.button() == 2 || e.shift_key() || e.ctrl_key();
                }
                2 => {
                    a.ptr.click_ok = false;
                    let (p, q) = (a.ptr.pts[0], a.ptr.pts[1]);
                    a.ptr.pinch_dist = ((p.1 - q.1).powi(2) + (p.2 - q.2).powi(2)).sqrt().max(1.0);
                    a.ptr.pinch_mid = ((p.1 + q.1) * 0.5, (p.2 + q.2) * 0.5);
                }
                _ => a.ptr.click_ok = false,
            }
        });
    });

    let (rc, cv) = (app.clone(), canvas.clone());
    dom::on(&target, "pointermove", move |e: PointerEvent| {
        let (x, y) = local_xy(&cv, &e);
        let id = e.pointer_id();
        with(&rc, |a| {
            let Some(i) = a.ptr.pts.iter().position(|p| p.0 == id) else { return };
            let (_, ox, oy) = a.ptr.pts[i];
            a.ptr.pts[i] = (id, x, y);
            match a.ptr.pts.len() {
                1 => {
                    let (dx, dy) = (x - ox, y - oy);
                    if ((x - a.ptr.down.0).powi(2) + (y - a.ptr.down.1).powi(2)).sqrt() > CLICK_SLOP {
                        a.ptr.click_ok = false;
                    }
                    let h = a.lay.css_h.max(1.0);
                    if a.ptr.pan {
                        a.cam.pan(dx, dy, h);
                    } else {
                        a.cam.orbit(dx, dy);
                    }
                }
                2 => {
                    let (p, q) = (a.ptr.pts[0], a.ptr.pts[1]);
                    let dist = ((p.1 - q.1).powi(2) + (p.2 - q.2).powi(2)).sqrt().max(1.0);
                    let mid = ((p.1 + q.1) * 0.5, (p.2 + q.2) * 0.5);
                    a.cam.zoom(a.ptr.pinch_dist / dist);
                    let h = a.lay.css_h.max(1.0);
                    a.cam.pan(mid.0 - a.ptr.pinch_mid.0, mid.1 - a.ptr.pinch_mid.1, h);
                    a.ptr.pinch_dist = dist;
                    a.ptr.pinch_mid = mid;
                }
                _ => {}
            }
        });
    });

    for name in ["pointerup", "pointercancel"] {
        let (rc, cv) = (app.clone(), canvas.clone());
        let cancel = name == "pointercancel";
        dom::on(&target, name, move |e: PointerEvent| {
            let (x, y) = local_xy(&cv, &e);
            let id = e.pointer_id();
            let _ = cv.release_pointer_capture(id);
            with(&rc, |a| {
                let single = a.ptr.pts.len() == 1;
                a.ptr.pts.retain(|p| p.0 != id);
                if !a.ptr.pts.is_empty() {
                    a.ptr.click_ok = false;
                }
                if single && !cancel && a.ptr.click_ok && a.pick {
                    a.ptr.click_ok = false;
                    a.pick_at(x, y);
                }
            });
        });
    }

    // Wheel zoom (needs a non-passive listener to keep the page from scrolling).
    let rc = app.clone();
    dom::on_active(&target, "wheel", move |e: WheelEvent| {
        e.prevent_default();
        let (mode, dy) = (e.delta_mode(), e.delta_y());
        with(&rc, |a| {
            let scale = match mode {
                1 => 16.0,
                2 => a.lay.css_h.max(1.0),
                _ => 1.0,
            };
            let d = (dy * scale).clamp(-600.0, 600.0);
            a.cam.zoom((d * 0.0015).exp());
        });
    });

    dom::on(&target, "contextmenu", move |e: Event| e.prevent_default());

    let rc = app.clone();
    dom::on(&target, "dblclick", move |_e: Event| {
        with(&rc, |a| a.fit_view());
    });

    // Losing the GL context (GPU reset, tab discard): stop drawing and rebuild when it is back.
    let rc = app.clone();
    dom::on(&target, "webglcontextlost", move |e: Event| {
        e.prevent_default();
        with(&rc, |a| {
            a.renderer = None;
            a.toast_key("msg.context", "info");
        });
    });
    let rc = app.clone();
    dom::on(&target, "webglcontextrestored", move |_e: Event| {
        with(&rc, |a| {
            a.init_renderer();
            a.dirty |= D_FLAGS | D_UI;
        });
    });
}
