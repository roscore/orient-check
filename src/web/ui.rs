//! Everything that writes to the side panel (wasm only): verdict card, statistics, recommendation cards,
//! the comparison table and the tab / sheet state.

use crate::analysis::{self, Level, Metrics};
use crate::i18n::{self, count, num, tr, trf, Lang};
use crate::search;

use super::app::{nice_step, App, SearchState, Tab};
use super::dom::{self, esc};

pub fn level_class(l: Level) -> &'static str {
    match l {
        Level::Printable => "lvl-ok",
        Level::Risky => "lvl-warn",
        Level::Fail => "lvl-bad",
    }
}

pub fn level_icon(l: Level) -> &'static str {
    match l {
        Level::Printable => "✓",
        Level::Risky => "!",
        Level::Fail => "✕",
    }
}

fn dot(level: Option<Level>) -> String {
    match level {
        Some(l) => format!("<i class='dot {}'></i>", level_class(l)),
        None => "<i class='dot'></i>".to_string(),
    }
}

fn stat_row(level: Option<Level>, label: &str, value: &str, unit: &str, sub: &str) -> String {
    format!(
        "<div class='stat'>{}<div class='s-main'><div class='s-label'>{}</div><div class='s-sub'>{}</div></div><div class='s-val'>{}<small>{}</small></div></div>",
        dot(level),
        esc(label),
        esc(sub),
        esc(value),
        esc(unit)
    )
}

/// Arrow and factor between two numbers. higher_better tells which direction is good (None: neutral).
fn change_cell(lang: Lang, a: f64, b: f64, higher_better: Option<bool>) -> String {
    let eps = 1e-6;
    let same = (a - b).abs() <= 0.02 * a.abs().max(b.abs()) + eps;
    if same {
        return format!("<span class='chg neutral'>≈ {}</span>", esc(tr(lang, "cmp.same")));
    }
    let tone = |up: bool| match higher_better {
        Some(hb) if hb == up => "good",
        Some(_) => "bad",
        None => "neutral",
    };
    if a <= eps && b > eps {
        return format!("<span class='chg {}'>▲ {}</span>", tone(true), esc(tr(lang, "cmp.new")));
    }
    if b <= eps && a > eps {
        return format!("<span class='chg {}'>▼ {}</span>", tone(false), esc(tr(lang, "cmp.gone")));
    }
    let r = b / a;
    if r > 1.0 {
        format!("<span class='chg {}'>▲ ×{}</span>", tone(true), esc(&num(r)))
    } else {
        format!("<span class='chg {}'>▼ ÷{}</span>", tone(false), esc(&num(1.0 / r)))
    }
}

fn level_badge(lang: Lang, l: Level) -> String {
    format!("<span class='badge {}'>{}</span>", level_class(l), esc(i18n::level_name(lang, l)))
}

fn thin_pct(m: &Metrics) -> Option<f64> {
    m.thin.map(|t| t.area_fraction * 100.0)
}

impl App {
    pub(super) fn refresh_ui(&mut self) {
        self.refresh_verdict();
        self.refresh_hud();
        self.refresh_stats();
        self.refresh_compare();
    }

    fn refresh_verdict(&self) {
        let lang = self.lang;
        let (Some(model), Some(m)) = (&self.model, &self.metrics) else {
            dom::set_class_name("verdict", "lvl-none");
            for id in ["v-name", "v-icon", "v-level", "v-reason", "v-fix"] {
                dom::set_text(id, "");
            }
            dom::set_hidden("v-apply", true);
            return;
        };
        let v = &m.verdict;
        dom::set_class_name("verdict", level_class(v.level));
        dom::set_text("v-name", &model.display_name(lang));
        dom::set_text("v-icon", level_icon(v.level));
        dom::set_text("v-level", i18n::level_name(lang, v.level));
        dom::set_text("v-reason", &i18n::reason_text(lang, &v.reason));
        let offer = self.better_rec().is_some() && v.level != Level::Printable;
        dom::set_text("v-fix", &i18n::fix_text(lang, v.fix, offer));
        dom::set_text("v-apply", tr(lang, "verdict.apply"));
        dom::set_hidden("v-apply", !offer);
    }

    fn refresh_hud(&self) {
        let lang = self.lang;
        let Some(model) = &self.model else {
            dom::set_html("hud-info", "");
            dom::set_text("grid-note", "");
            return;
        };
        let p = &model.prep;
        let size = format!("{} × {} × {}", num(self.ext[0]), num(self.ext[1]), num(self.ext[2]));
        let html = format!(
            "<span><b>{}</b> {}</span><span>{} <b>{}</b> mm³</span><span>{} <b>{}</b> mm</span>",
            esc(&count(p.tris.len())),
            esc(tr(lang, "hud.tris")),
            esc(tr(lang, "hud.volume")),
            esc(&num(p.volume)),
            esc(tr(lang, "hud.size")),
            esc(&size)
        );
        dom::set_html("hud-info", &html);
        let major = nice_step(p.bounds.diag() / 5.0);
        dom::set_text("grid-note", &trf(lang, "grid.note", &[("n", &num(major))]));
    }

    fn refresh_stats(&self) {
        let lang = self.lang;
        let (Some(model), Some(m)) = (&self.model, &self.metrics) else {
            dom::set_html("stats", "");
            return;
        };
        let comp = analysis::component_levels(m);
        let mut html = String::new();

        // bed contact
        let contact_sub = if m.contact_tris > 0 {
            trf(lang, "stat.contact.sub", &[("n", &count(m.contact_tris)), ("tol", &num(self.params.tol))])
        } else {
            tr(lang, "stat.contact.none").to_string()
        };
        html += &stat_row(Some(comp[analysis::COMP_CONTACT]), tr(lang, "stat.contact"), &num(m.contact_area), "mm²", &contact_sub);

        // height
        html += &stat_row(None, tr(lang, "stat.height"), &num(m.height), "mm", tr(lang, "stat.height.sub"));

        // tip-over
        let tip_val = if m.contact_tris == 0 {
            "–".to_string()
        } else if m.slenderness >= 999.0 {
            "≥ 999".to_string()
        } else {
            num(m.slenderness)
        };
        html += &stat_row(
            Some(comp[analysis::COMP_TIP]),
            tr(lang, "stat.tip"),
            &tip_val,
            "×",
            &trf(lang, "stat.tip.sub", &[("w", &num(m.min_width))]),
        );

        // centre of mass
        let (com_val, com_sub) = if m.com_inside {
            (
                tr(lang, "stat.com.in"),
                trf(lang, "stat.com.in.sub", &[("margin", &num(m.com_margin)), ("angle", &num(m.tip_angle))]),
            )
        } else {
            (tr(lang, "stat.com.out"), trf(lang, "stat.com.out.sub", &[("dist", &num(m.com_outside_dist()))]))
        };
        html += &stat_row(Some(comp[analysis::COMP_COM]), tr(lang, "stat.com"), com_val, "", &com_sub);

        // overhang and support
        let pct = if m.surface_area > 0.0 { m.overhang_area / m.surface_area * 100.0 } else { 0.0 };
        html += &stat_row(
            None,
            &trf(lang, "stat.overhang", &[("deg", &num(self.params.overhang_deg))]),
            &num(m.overhang_area),
            "mm²",
            &trf(lang, "stat.overhang.sub", &[("pct", &num(pct))]),
        );
        html += &stat_row(
            Some(comp[analysis::COMP_SUPPORT]),
            tr(lang, "stat.support"),
            &num(m.support_share),
            "%",
            &trf(lang, "stat.support.sub", &[("v", &num(m.support_volume))]),
        );

        // thin regions
        let thin_label = trf(lang, "stat.thin", &[("n", &num(self.params.nozzle))]);
        match &m.thin {
            Some(t) => {
                let sub = if t.tris > 0 && t.min_thickness.is_finite() {
                    trf(lang, "stat.thin.sub", &[("t", &num(t.min_thickness))])
                } else {
                    tr(lang, "stat.thin.none").to_string()
                };
                html += &stat_row(Some(comp[analysis::COMP_THIN]), &thin_label, &num(t.area_fraction * 100.0), "%", &sub);
            }
            None => html += &stat_row(None, &thin_label, "…", "", tr(lang, "stat.thin.wait")),
        }

        // model
        let p = &model.prep;
        let size = format!("{} × {} × {}", num(self.ext[0]), num(self.ext[1]), num(self.ext[2]));
        let mut sub = trf(lang, "stat.model.sub", &[("size", &size), ("vol", &num(p.volume))]);
        if !p.closed {
            sub += " · ";
            sub += tr(lang, "stat.model.open");
        }
        if p.flipped {
            sub += " · ";
            sub += tr(lang, "stat.model.fixed");
        }
        if p.dropped > 0 {
            sub += " · ";
            sub += &trf(lang, "stat.model.dropped", &[("n", &count(p.dropped))]);
        }
        html += &stat_row(None, tr(lang, "stat.model"), &count(p.tris.len()), tr(lang, "hud.tris"), &sub);

        dom::set_html("stats", &html);
    }

    fn refresh_compare(&self) {
        let lang = self.lang;
        let has_pin = self.pin.is_some();
        dom::set_hidden("btn-apply-a", !has_pin);
        dom::set_hidden("btn-unpin", !has_pin);
        let (Some(pin), Some(now)) = (&self.pin, &self.metrics) else {
            dom::set_html("compare", &format!("<p class='note'>{}</p>", esc(tr(lang, "cmp.empty"))));
            return;
        };
        let a = &pin.metrics;
        let diag = self.model.as_ref().map_or(1.0, |m| m.prep.bounds.diag());
        let (sa, sn) = (search::score_of_cost(search::cost_of(a, diag)), search::score_of_cost(self.cur_cost));
        let mut rows = String::new();
        let mut row = |label: &str, va: String, vn: String, ch: String| {
            rows += &format!(
                "<tr><th>{}</th><td>{}</td><td>{}</td><td>{}</td></tr>",
                esc(label),
                va,
                vn,
                ch
            );
        };

        // verdict
        let (la, ln) = (a.verdict.level, now.verdict.level);
        let verdict_change = if la == ln {
            format!("<span class='chg neutral'>≈ {}</span>", esc(tr(lang, "cmp.same")))
        } else if ln < la {
            "<span class='chg good'>▲</span>".to_string()
        } else {
            "<span class='chg bad'>▼</span>".to_string()
        };
        row(tr(lang, "cmp.verdict"), level_badge(lang, la), level_badge(lang, ln), verdict_change);
        row(tr(lang, "cmp.score"), esc(&format!("{:.0}", sa)), esc(&format!("{:.0}", sn)), change_cell(lang, sa, sn, Some(true)));
        row(
            tr(lang, "cmp.contact"),
            esc(&num(a.contact_area)),
            esc(&num(now.contact_area)),
            change_cell(lang, a.contact_area, now.contact_area, Some(true)),
        );
        row(tr(lang, "cmp.height"), esc(&num(a.height)), esc(&num(now.height)), change_cell(lang, a.height, now.height, None));
        let tip = |m: &Metrics| if m.contact_tris == 0 { 999.0 } else { m.slenderness };
        row(tr(lang, "cmp.tip"), esc(&num(tip(a))), esc(&num(tip(now))), change_cell(lang, tip(a), tip(now), Some(false)));
        let com_text = |m: &Metrics| esc(tr(lang, if m.com_inside { "cmp.com.in" } else { "cmp.com.out" }));
        let com_change = if a.com_inside == now.com_inside {
            format!("<span class='chg neutral'>≈ {}</span>", esc(tr(lang, "cmp.same")))
        } else if now.com_inside {
            "<span class='chg good'>▲</span>".to_string()
        } else {
            "<span class='chg bad'>▼</span>".to_string()
        };
        row(tr(lang, "cmp.com"), com_text(a), com_text(now), com_change);
        row(
            tr(lang, "cmp.overhang"),
            esc(&num(a.overhang_area)),
            esc(&num(now.overhang_area)),
            change_cell(lang, a.overhang_area, now.overhang_area, Some(false)),
        );
        row(
            tr(lang, "cmp.support"),
            esc(&num(a.support_share)),
            esc(&num(now.support_share)),
            change_cell(lang, a.support_share, now.support_share, Some(false)),
        );
        match (thin_pct(a), thin_pct(now)) {
            (Some(ta), Some(tn)) => row(tr(lang, "cmp.thin"), esc(&num(ta)), esc(&num(tn)), change_cell(lang, ta, tn, Some(false))),
            _ => row(tr(lang, "cmp.thin"), "…".to_string(), "…".to_string(), String::new()),
        }

        let html = format!(
            "<table class='cmp'><thead><tr><th>{}</th><th>{}</th><th>{}</th><th>{}</th></tr></thead><tbody>{}</tbody></table>",
            esc(tr(lang, "cmp.item")),
            esc(tr(lang, "cmp.a")),
            esc(tr(lang, "cmp.now")),
            esc(tr(lang, "cmp.change")),
            rows
        );
        dom::set_html("compare", &html);
    }

    /// Progress text and bar of the running search.
    pub(super) fn update_search_bar(&self) {
        let (pct, big) = match &self.job {
            Some(job) => ((job.progress() * 100.0).floor() as i32, job.is_reduced()),
            None => (0, false),
        };
        let key = if big { "search.run.big" } else { "search.run" };
        dom::set_text("search-text", &trf(self.lang, key, &[("pct", &pct.to_string())]));
        dom::set_style("search-bar", "--p", &format!("{}%", pct));
    }

    pub(super) fn refresh_recs(&mut self) {
        let lang = self.lang;
        let busy = matches!(self.search_state, SearchState::Pending | SearchState::Running);
        dom::set_hidden("search-bar", !busy);
        if busy {
            self.update_search_bar();
            dom::set_html("recs", "");
            return;
        }
        if self.model.is_none() {
            dom::set_html("recs", "");
            return;
        }
        let cur_down = -self.rot.r[2];
        let cos_same = 3f64.to_radians().cos();
        let mut html = String::new();
        for (i, r) in self.recs.iter().enumerate() {
            let m = &r.metrics;
            let is_cur = r.down.dot(cur_down) > cos_same;
            let stats = trf(
                lang,
                "rec.stats",
                &[("c", &num(m.contact_area)), ("h", &num(m.height)), ("s", &num(m.support_share))],
            );
            let same = match self.recs[..i].iter().position(|q| crate::search::similar(&q.metrics, m)) {
                Some(j) => format!(
                    "<span class='rec-same'>{}</span>",
                    esc(&trf(lang, "rec.same", &[("n", &(j + 1).to_string())]))
                ),
                None => String::new(),
            };
            html += &format!(
                "<button class='rec{}' data-rec='{}'><span class='rec-top'><b>{}</b>{}<span class='rec-score'>{}</span></span><span class='rec-stats'>{}</span>{}<span class='rec-go'>{}</span></button>",
                if is_cur { " cur" } else { "" },
                i,
                esc(&trf(lang, "rec.rank", &[("n", &(i + 1).to_string())])),
                level_badge(lang, m.verdict.level),
                esc(&trf(lang, "rec.score", &[("n", &format!("{:.0}", r.score))])),
                esc(&stats),
                same,
                esc(tr(lang, if is_cur { "rec.current" } else { "rec.apply" }))
            );
        }
        if self.recs.is_empty() {
            html += &format!("<p class='note'>{}</p>", esc(tr(lang, "search.none")));
        } else {
            html += &format!(
                "<p class='note'>{}{}</p>",
                esc(&trf(lang, "search.done", &[("n", &count(self.search_cands))])),
                if self.recs.len() < 3 { format!(" · {}", esc(tr(lang, "search.few"))) } else { String::new() }
            );
        }
        dom::set_html("recs", &html);
    }

    // --- tabs, sheet, legend ----------------------------------------------------------------

    pub(super) fn set_tab(&mut self, tab: Tab) {
        self.tab = tab;
        for el in dom::query_all(".tab") {
            let on = el.get_attribute("data-tab").as_deref() == Some(tab.key());
            let _ = el.class_list().toggle_with_force("on", on);
        }
        for t in [Tab::Result, Tab::Orient, Tab::Settings] {
            dom::set_class_on(&format!("pane-{}", t.key()), "on", t == tab);
        }
    }

    pub(super) fn set_sheet(&mut self, open: bool) {
        self.sheet_open = open;
        dom::set_class_on("panel", "collapsed", !open);
        self.anim_until = dom::now() + 520.0;
        self.fit_until = self.anim_until;
        self.request_frame();
    }

    pub(super) fn sync_legend(&self) {
        for el in dom::query_all(".lg") {
            let bit: i32 = el.get_attribute("data-ov").and_then(|s| s.parse().ok()).unwrap_or(0);
            let _ = el.class_list().toggle_with_force("on", self.mask & bit != 0);
        }
    }
}
