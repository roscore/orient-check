//! PNG export (wasm only): the 3D view and a report card drawn into one 2D canvas, saved through a local blob.

use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{CanvasRenderingContext2d, HtmlAnchorElement, HtmlCanvasElement};

use crate::analysis::{self, Level, Metrics};
use crate::i18n::{self, num, tr, trf, Lang};
use crate::search;

use super::app::{nice_step, App};
use super::dom;

const OUT_W: i32 = 1600;
const OUT_H: i32 = 900;
/// Left edge and width of the report card.
const CARD_X: f64 = 1056.0;
const CARD_W: f64 = 512.0;
const FONT: &str = "'Segoe UI', 'Malgun Gothic', 'Apple SD Gothic Neo', 'Noto Sans CJK KR', 'Noto Sans KR', sans-serif";

fn level_color(l: Level) -> &'static str {
    match l {
        Level::Printable => "#3ddc97",
        Level::Risky => "#f5b942",
        Level::Fail => "#ff6b6b",
    }
}

fn font(weight: u32, px: f64) -> String {
    format!("{} {}px {}", weight, px, FONT)
}

fn text_w(ctx: &CanvasRenderingContext2d, s: &str) -> f64 {
    ctx.measure_text(s).map(|m| m.width()).unwrap_or(0.0)
}

/// Cut a line to a width, adding an ellipsis.
fn ellipsize(ctx: &CanvasRenderingContext2d, s: &str, max_w: f64) -> String {
    if text_w(ctx, s) <= max_w {
        return s.to_string();
    }
    let mut out: Vec<char> = s.chars().collect();
    while !out.is_empty() {
        out.pop();
        let cand: String = out.iter().collect::<String>() + "…";
        if text_w(ctx, &cand) <= max_w {
            return cand;
        }
    }
    String::new()
}

/// Greedy word wrap; text without spaces (Korean runs) breaks between characters.
fn wrap(ctx: &CanvasRenderingContext2d, text: &str, max_w: f64, max_lines: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for ch in text.chars() {
        if ch == '\n' {
            lines.push(std::mem::take(&mut cur));
            continue;
        }
        let mut trial = cur.clone();
        trial.push(ch);
        if !cur.is_empty() && text_w(ctx, &trial) > max_w {
            if ch != ' ' {
                if let Some(pos) = cur.rfind(' ') {
                    let rest = cur[pos + 1..].to_string();
                    cur.truncate(pos);
                    lines.push(std::mem::take(&mut cur));
                    cur = rest;
                } else {
                    lines.push(std::mem::take(&mut cur));
                }
                cur.push(ch);
            } else {
                lines.push(std::mem::take(&mut cur));
            }
        } else if !(cur.is_empty() && ch == ' ') {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    if lines.len() > max_lines {
        lines.truncate(max_lines);
        if let Some(last) = lines.last_mut() {
            *last = ellipsize(ctx, &(last.clone() + "…"), max_w);
        }
    }
    lines
}

fn round_rect(ctx: &CanvasRenderingContext2d, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w * 0.5).min(h * 0.5);
    ctx.begin_path();
    ctx.move_to(x + r, y);
    let _ = ctx.arc_to(x + w, y, x + w, y + h, r);
    let _ = ctx.arc_to(x + w, y + h, x, y + h, r);
    let _ = ctx.arc_to(x, y + h, x, y, r);
    let _ = ctx.arc_to(x, y, x + w, y, r);
    ctx.close_path();
}

fn text_at(ctx: &CanvasRenderingContext2d, s: &str, x: f64, y: f64) {
    let _ = ctx.fill_text(s, x, y);
}

struct Row {
    label: String,
    value: String,
    level: Option<Level>,
}

fn stat_rows(lang: Lang, m: &Metrics, app: &App) -> Vec<Row> {
    let comp = analysis::component_levels(m);
    let tip = if m.contact_tris == 0 {
        "–".to_string()
    } else if m.slenderness >= 999.0 {
        "≥ 999 ×".to_string()
    } else {
        format!("{} ×", num(m.slenderness))
    };
    let com = if m.com_inside {
        tr(lang, "stat.com.in").to_string()
    } else {
        tr(lang, "stat.com.out").to_string()
    };
    let thin = match &m.thin {
        Some(t) => format!("{} %", num(t.area_fraction * 100.0)),
        None => "…".to_string(),
    };
    vec![
        Row { label: tr(lang, "stat.contact").to_string(), value: format!("{} mm²", num(m.contact_area)), level: Some(comp[analysis::COMP_CONTACT]) },
        Row { label: tr(lang, "stat.height").to_string(), value: format!("{} mm", num(m.height)), level: None },
        Row { label: tr(lang, "png.tip").to_string(), value: tip, level: Some(comp[analysis::COMP_TIP]) },
        Row { label: tr(lang, "stat.com").to_string(), value: com, level: Some(comp[analysis::COMP_COM]) },
        Row {
            label: trf(lang, "png.overhang", &[("deg", &num(app.params.overhang_deg))]),
            value: format!("{} mm²", num(m.overhang_area)),
            level: None,
        },
        Row { label: tr(lang, "stat.support").to_string(), value: format!("{} %", num(m.support_share)), level: Some(comp[analysis::COMP_SUPPORT]) },
        Row {
            label: trf(lang, "stat.thin", &[("n", &num(app.params.nozzle))]),
            value: thin,
            level: Some(comp[analysis::COMP_THIN]),
        },
    ]
}

impl App {
    /// Render the scene at a fixed size, add the report card and download the result.
    pub(super) fn export_png(&mut self) {
        match self.build_png() {
            Ok(()) => {}
            Err(e) => {
                dom::log_error(&format!("PNG export failed: {}", e));
                self.toast_key("err.png", "err");
            }
        }
    }

    fn build_png(&mut self) -> Result<(), String> {
        if self.renderer.is_none() || self.model.is_none() || self.metrics.is_none() {
            return Err("nothing to export".to_string());
        }
        // 1. The 3D view, rendered with the same state at a fixed size.
        let mut cam = self.cam;
        cam.set_insets(1.0, 1.0, 0.0, 0.0, 0.35, 0.0);
        let size = crate::math::Vec3::new(self.ext[0], self.ext[1], self.ext[2]);
        if size.is_finite() && size.len() > 0.0 {
            cam.fit(size, 1.0);
            cam.yaw = self.cam.yaw;
            cam.pitch = self.cam.pitch;
        }
        self.canvas.set_width(OUT_W as u32);
        self.canvas.set_height(OUT_H as u32);
        self.draw(&cam, OUT_W, OUT_H, 3.0);

        // 2. Compose into a 2D canvas (must happen in this task, the GL buffer is not preserved).
        let out: HtmlCanvasElement = dom::document()
            .create_element("canvas")
            .map_err(|_| "canvas".to_string())?
            .dyn_into()
            .map_err(|_| "canvas cast".to_string())?;
        out.set_width(OUT_W as u32);
        out.set_height(OUT_H as u32);
        let ctx: CanvasRenderingContext2d = out
            .get_context("2d")
            .map_err(|_| "2d context".to_string())?
            .ok_or_else(|| "2d context missing".to_string())?
            .dyn_into()
            .map_err(|_| "2d cast".to_string())?;
        ctx.set_fill_style_str("#0e121a");
        ctx.fill_rect(0.0, 0.0, OUT_W as f64, OUT_H as f64);
        ctx.draw_image_with_html_canvas_element(&self.canvas, 0.0, 0.0).map_err(|_| "draw_image".to_string())?;
        let drawn = self.draw_report(&ctx);

        // 3. Put the live view back before anything else can observe the odd size.
        self.measure();
        self.render();
        self.request_frame();
        drawn?;

        // 4. Save through a blob URL (no network involved).
        let name = format!("orient-check_{}.png", self.model.as_ref().map(|m| m.file_stem()).unwrap_or_else(|| "model".to_string()));
        let weak = self.me.clone();
        let cb = Closure::once_into_js(move |blob: JsValue| {
            let ok = blob.dyn_into::<web_sys::Blob>().ok().map_or(false, |b| download_blob(&b, &name));
            if let Some(rc) = weak.upgrade() {
                if let Ok(mut a) = rc.try_borrow_mut() {
                    if ok {
                        a.toast_key("msg.png", "ok");
                    } else {
                        a.toast_key("err.png", "err");
                    }
                }
            }
        });
        out.to_blob(cb.unchecked_ref()).map_err(|_| "to_blob".to_string())
    }

    fn draw_report(&self, ctx: &CanvasRenderingContext2d) -> Result<(), String> {
        let lang = self.lang;
        let (Some(model), Some(m)) = (&self.model, &self.metrics) else {
            return Err("no data".to_string());
        };
        let v = &m.verdict;
        let accent = level_color(v.level);

        // Corner texts on the 3D view.
        ctx.set_text_baseline("alphabetic");
        ctx.set_fill_style_str("rgba(230, 236, 246, 0.92)");
        ctx.set_font(&font(700, 26.0));
        text_at(ctx, "orient-check", 36.0, 56.0);
        ctx.set_fill_style_str("rgba(160, 172, 192, 0.95)");
        ctx.set_font(&font(400, 17.0));
        let diag = model.prep.bounds.diag();
        let note = format!(
            "{} {} · {} {} mm · {}",
            i18n::count(model.prep.tris.len()),
            tr(lang, "hud.tris"),
            tr(lang, "hud.size"),
            format_args!("{} × {} × {}", num(self.ext[0]), num(self.ext[1]), num(self.ext[2])),
            trf(lang, "grid.note", &[("n", &num(nice_step(diag / 5.0)))])
        );
        text_at(ctx, &ellipsize(ctx, &note, CARD_X - 72.0), 36.0, 84.0);

        // Card.
        let (cx, cy, cw, ch) = (CARD_X, 32.0, CARD_W, OUT_H as f64 - 64.0);
        round_rect(ctx, cx, cy, cw, ch, 22.0);
        ctx.set_fill_style_str("rgba(16, 21, 31, 0.94)");
        ctx.fill();
        ctx.set_line_width(2.0);
        ctx.set_stroke_style_str("rgba(120, 136, 164, 0.35)");
        ctx.stroke();

        let pad = 32.0;
        let (x0, inner_w) = (cx + pad, cw - pad * 2.0);
        let mut y = cy + 52.0;

        ctx.set_fill_style_str("rgba(150, 164, 188, 1)");
        ctx.set_font(&font(600, 17.0));
        text_at(ctx, &ellipsize(ctx, tr(lang, "png.title"), inner_w), x0, y);
        y += 36.0;
        ctx.set_fill_style_str("#eef2f9");
        ctx.set_font(&font(700, 25.0));
        text_at(ctx, &ellipsize(ctx, &model.display_name(lang), inner_w), x0, y);
        y += 26.0;

        // Verdict badge.
        let badge_h = 84.0;
        round_rect(ctx, x0, y, inner_w, badge_h, 16.0);
        ctx.set_fill_style_str(accent);
        ctx.fill();
        ctx.set_fill_style_str("#0b0f16");
        ctx.set_font(&font(800, 44.0));
        let label = format!("{}  {}", super::ui::level_icon(v.level), i18n::level_name(lang, v.level));
        text_at(ctx, &ellipsize(ctx, &label, inner_w - 40.0), x0 + 24.0, y + 58.0);
        y += badge_h + 34.0;

        // Reason and fix.
        ctx.set_fill_style_str("#dfe6f2");
        ctx.set_font(&font(600, 21.0));
        for line in wrap(ctx, &i18n::reason_text(lang, &v.reason), inner_w, 3) {
            text_at(ctx, &line, x0, y);
            y += 29.0;
        }
        y += 6.0;
        ctx.set_fill_style_str(accent);
        ctx.set_font(&font(500, 19.0));
        let fix = i18n::fix_text(lang, v.fix, false);
        for line in wrap(ctx, &fix, inner_w, 3) {
            text_at(ctx, &line, x0, y);
            y += 27.0;
        }
        y += 14.0;

        // Divider and statistics.
        ctx.set_fill_style_str("rgba(120, 136, 164, 0.3)");
        ctx.fill_rect(x0, y, inner_w, 2.0);
        y += 34.0;
        for row in stat_rows(lang, m, self) {
            if let Some(l) = row.level {
                ctx.begin_path();
                let _ = ctx.arc(x0 + 8.0, y - 7.0, 6.0, 0.0, std::f64::consts::TAU);
                ctx.set_fill_style_str(level_color(l));
                ctx.fill();
            }
            ctx.set_fill_style_str("rgba(176, 188, 208, 1)");
            ctx.set_font(&font(500, 18.0));
            text_at(ctx, &ellipsize(ctx, &row.label, inner_w * 0.56), x0 + 26.0, y);
            ctx.set_fill_style_str("#f1f4fa");
            ctx.set_font(&font(700, 19.0));
            ctx.set_text_align("right");
            text_at(ctx, &ellipsize(ctx, &row.value, inner_w * 0.38), x0 + inner_w, y);
            ctx.set_text_align("left");
            y += 34.0;
        }

        // The pinned orientation, when there is one.
        if let Some(pin) = &self.pin {
            y += 4.0;
            ctx.set_fill_style_str("rgba(120, 136, 164, 0.3)");
            ctx.fill_rect(x0, y, inner_w, 2.0);
            y += 30.0;
            ctx.set_fill_style_str("rgba(150, 164, 188, 1)");
            ctx.set_font(&font(600, 16.0));
            text_at(ctx, &ellipsize(ctx, tr(lang, "png.pinned"), inner_w), x0, y);
            y += 28.0;
            let diag = model.prep.bounds.diag();
            let (sa, sn) = (search::score_of_cost(search::cost_of(&pin.metrics, diag)), search::score_of_cost(self.cur_cost));
            ctx.set_fill_style_str(level_color(pin.metrics.verdict.level));
            ctx.set_font(&font(700, 18.0));
            let a_line = format!("A  {} · {:.0}", i18n::level_name(lang, pin.metrics.verdict.level), sa);
            text_at(ctx, &ellipsize(ctx, &a_line, inner_w), x0, y);
            y += 26.0;
            ctx.set_fill_style_str(accent);
            let n_line = format!("{}  {} · {:.0}", tr(lang, "cmp.now"), i18n::level_name(lang, v.level), sn);
            text_at(ctx, &ellipsize(ctx, &n_line, inner_w), x0, y);
        }

        // Footer.
        ctx.set_fill_style_str("rgba(140, 154, 178, 1)");
        ctx.set_font(&font(400, 15.0));
        text_at(ctx, &ellipsize(ctx, tr(lang, "png.footer"), inner_w), x0, cy + ch - 24.0);
        Ok(())
    }
}

/// Download a blob through a temporary link; true when the click could be issued.
fn download_blob(blob: &web_sys::Blob, name: &str) -> bool {
    let Ok(url) = web_sys::Url::create_object_url_with_blob(blob) else { return false };
    let doc = dom::document();
    let Some(body) = doc.body() else { return false };
    let Ok(el) = doc.create_element("a") else { return false };
    let Ok(a) = el.dyn_into::<HtmlAnchorElement>() else { return false };
    a.set_href(&url);
    a.set_download(name);
    let _ = a.set_attribute("hidden", "");
    if body.append_child(&a).is_err() {
        return false;
    }
    a.click();
    a.remove();
    let _ = dom::set_timeout(4000, move || {
        let _ = web_sys::Url::revoke_object_url(&url);
    });
    true
}
