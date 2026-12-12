//! Texts (Korean first, English second) and number formatting.
//!
//! Pure Rust so that it can be tested on the host: the tests check that every key used by
//! index.html and by the browser code exists in the table, in both languages.

use crate::analysis::{Fix, Level, Reason};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Ko,
    En,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::Ko => "ko",
            Lang::En => "en",
        }
    }

    pub fn from_code(s: &str) -> Option<Lang> {
        match s.trim().to_ascii_lowercase().as_str() {
            "ko" | "kr" | "ko-kr" => Some(Lang::Ko),
            "en" | "en-us" | "en-gb" => Some(Lang::En),
            _ => None,
        }
    }

    pub fn other(self) -> Lang {
        match self {
            Lang::Ko => Lang::En,
            Lang::En => Lang::Ko,
        }
    }
}

/// Look a text up. Unknown keys come back unchanged so that a typo is visible instead of blank.
pub fn tr<'a>(lang: Lang, key: &'a str) -> &'a str {
    for (k, ko, en) in TABLE {
        if *k == key {
            return match lang {
                Lang::Ko if !ko.is_empty() => ko,
                _ => en,
            };
        }
    }
    key
}

/// Replace {name} placeholders.
pub fn fill(template: &str, vals: &[(&str, &str)]) -> String {
    let mut out = template.to_string();
    for (k, v) in vals {
        out = out.replace(&format!("{{{}}}", k), v);
    }
    out
}

/// Look a text up and fill its placeholders.
pub fn trf(lang: Lang, key: &str, vals: &[(&str, &str)]) -> String {
    fill(tr(lang, key), vals)
}

/// Compact number: thousands separated, one decimal from 10 up, two below.
pub fn num(x: f64) -> String {
    if !x.is_finite() {
        return "–".to_string();
    }
    let a = x.abs();
    if a == 0.0 {
        "0".to_string()
    } else if a >= 100.0 {
        group(&format!("{:.0}", x))
    } else if a >= 10.0 {
        format!("{:.1}", x)
    } else if a >= 0.01 {
        format!("{:.2}", x)
    } else if x < 0.0 {
        "-0.00".to_string()
    } else {
        "<0.01".to_string()
    }
}

/// Insert thousands separators into a plain integer string.
pub fn group(s: &str) -> String {
    let (sign, digits) = match s.strip_prefix('-') {
        Some(d) => ("-", d),
        None => ("", s),
    };
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    format!("{}{}", sign, out)
}

/// A count with thousands separators.
pub fn count(n: usize) -> String {
    group(&n.to_string())
}

pub fn level_key(l: Level) -> &'static str {
    match l {
        Level::Printable => "level.ok",
        Level::Risky => "level.risky",
        Level::Fail => "level.fail",
    }
}

pub fn level_name(lang: Lang, l: Level) -> &'static str {
    tr(lang, level_key(l))
}

/// The one-sentence reason behind the verdict.
pub fn reason_text(lang: Lang, r: &Reason) -> String {
    match *r {
        Reason::Empty => tr(lang, "reason.empty").to_string(),
        Reason::NoContact => tr(lang, "reason.nocontact").to_string(),
        Reason::TinyContact { area, height } => trf(lang, "reason.tiny", &[("area", &num(area)), ("height", &num(height))]),
        Reason::TipOver { ratio } => trf(lang, "reason.tip", &[("ratio", &num(ratio))]),
        Reason::NarrowBase { ratio } => trf(lang, "reason.base", &[("ratio", &format!("{:.4}", ratio))]),
        Reason::ComOutside { dist } => trf(lang, "reason.com", &[("dist", &num(dist))]),
        Reason::Support { share } => trf(lang, "reason.support", &[("share", &num(share))]),
        Reason::ThinWalls { fraction } => trf(lang, "reason.thin", &[("pct", &num(fraction * 100.0))]),
        Reason::Ok => tr(lang, "reason.ok").to_string(),
    }
}

/// The one-sentence fix. With "rec" the sentence points at the recommended orientation.
pub fn fix_text(lang: Lang, f: Fix, rec: bool) -> String {
    let key = match (f, rec) {
        (Fix::None, _) => "fix.none",
        (Fix::LayFlat, false) => "fix.lay",
        (Fix::LayFlat, true) => "fix.lay_rec",
        (Fix::Reorient, false) => "fix.reorient",
        (Fix::Reorient, true) => "fix.reorient_rec",
        (Fix::Thicken, _) => "fix.thicken",
    };
    tr(lang, key).to_string()
}

/// (key, Korean, English)
const TABLE: &[(&str, &str, &str)] = &[
    // --- page chrome -------------------------------------------------------------------------
    ("brand.sub", "출력 전 방향 검사기", "pre-print orientation check"),
    ("btn.open", "파일 열기", "Open file"),
    ("btn.samples", "샘플 ▾", "Samples ▾"),
    ("btn.png", "PNG 저장", "Save PNG"),
    ("btn.lang", "언어 전환 / Switch language", "Switch language / 언어 전환"),
    ("sheet.toggle", "패널 펼치기 / 접기", "Expand or collapse the panel"),
    ("sample.cube", "정육면체 20 mm", "Cube 20 mm"),
    ("sample.rod", "서 있는 막대 3×3×60", "Standing rod 3×3×60"),
    ("sample.plate", "납작한 판 60×40×3", "Flat plate 60×40×3"),
    ("sample.wall", "얇은 벽 0.3 mm", "Thin wall 0.3 mm"),
    ("sample.r28", "R28형 · 뾰족한 끝으로 선 부품", "R28-like · part balanced on a tip"),
    ("sample.bracket", "L자 브래킷", "L bracket"),
    ("sample.prefix", "샘플", "Sample"),
    // --- landing / drop ----------------------------------------------------------------------
    ("drop.title", "STL 또는 3MF 파일을 여기에 놓으세요", "Drop an STL or 3MF file here"),
    (
        "drop.sub",
        "출력하기 전에 방향이 괜찮은지 확인합니다. 접촉 면적, 전도 위험, 오버행, 얇은 벽을 한눈에 보여 드려요.",
        "Check how a part sits on the bed before you print it: contact area, tip-over risk, overhangs and thin walls at a glance.",
    ),
    ("drop.samples", "또는 샘플로 먼저 체험해 보세요", "or try a built-in sample first"),
    (
        "drop.privacy",
        "파일은 이 브라우저 밖으로 나가지 않습니다. 업로드, 분석 도구, 외부 요청이 전혀 없습니다.",
        "Your file never leaves this browser. No uploads, no analytics, no external requests.",
    ),
    ("drop.release", "놓으면 불러옵니다", "Release to open"),
    // --- viewport ----------------------------------------------------------------------------
    ("ov.contact", "베드 접촉", "Bed contact"),
    ("ov.contact.tip", "초록: 베드에 닿는 면 (눌러서 켜고 끄기)", "Green: faces touching the bed (click to toggle)"),
    ("ov.overhang", "오버행", "Overhang"),
    ("ov.overhang.tip", "빨강: 임계각을 넘는 아래쪽 면 (눌러서 켜고 끄기)", "Red: downward faces beyond the critical angle (click to toggle)"),
    ("ov.thin", "얇은 영역", "Thin"),
    ("ov.thin.tip", "노랑: 노즐 폭보다 얇은 부분, 근사값 (눌러서 켜고 끄기)", "Yellow: thinner than the nozzle, approximate (click to toggle)"),
    ("grid.note", "격자 {n} mm", "grid {n} mm"),
    ("pick.hint", "베드에 놓을 면을 클릭하세요 · Esc로 취소", "Click the face that should rest on the bed · Esc cancels"),
    ("hud.tris", "삼각형", "triangles"),
    ("hud.volume", "부피", "volume"),
    ("hud.size", "크기", "size"),
    // --- verdict card ------------------------------------------------------------------------
    ("verdict.label", "판정", "Verdict"),
    ("verdict.apply", "추천 1 적용", "Apply pick 1"),
    ("level.ok", "출력 가능", "Printable"),
    ("level.risky", "위험", "Risky"),
    ("level.fail", "실패 예상", "Likely fail"),
    ("reason.empty", "모델에 쓸 수 있는 삼각형이 없습니다.", "The model has no usable triangles."),
    (
        "reason.nocontact",
        "베드에 닿는 평평한 면이 없어 점이나 모서리로 서 있는 자세입니다.",
        "No flat face touches the bed, so the part would stand on a point or an edge.",
    ),
    (
        "reason.tiny",
        "높이 {height} mm인데 베드에 닿는 면적은 {area} mm²뿐이라 첫 층이 붙기 어렵고 출력 중 쓰러질 가능성이 큽니다.",
        "Only {area} mm² touches the bed at {height} mm tall, so the first layer will barely stick and the part is likely to topple mid-print.",
    ),
    (
        "reason.tip",
        "높이가 접촉면 최소 폭의 {ratio}배라 출력 중 흔들리거나 쓰러질 위험이 있습니다.",
        "The part is {ratio}x taller than the narrowest width of its footprint and can wobble or tip over while printing.",
    ),
    (
        "reason.base",
        "높이에 비해 바닥 접촉이 너무 작습니다 (접촉 면적 ÷ 높이² = {ratio}).",
        "The footprint is too small for this height (contact area / height² = {ratio}).",
    ),
    (
        "reason.com",
        "무게중심이 접촉면 밖으로 {dist} mm 벗어나 있어 자세가 불안정합니다.",
        "The centre of mass lies {dist} mm outside the contact footprint, so the part is unstable.",
    ),
    (
        "reason.support",
        "지지대가 부품 부피의 약 {share}%나 필요합니다.",
        "Supports would need about {share}% of the part's volume.",
    ),
    (
        "reason.thin",
        "표면의 {pct}%가 노즐 폭보다 얇아 제대로 출력되지 않을 수 있습니다.",
        "{pct}% of the surface is thinner than the nozzle width and may not print properly.",
    ),
    (
        "reason.ok",
        "접촉 면적, 전도 위험, 오버행 모두 이 방향에서는 문제가 없어 보입니다.",
        "Contact area, tip-over risk and overhangs all look fine in this orientation.",
    ),
    ("fix.none", "따로 고칠 것은 없습니다.", "Nothing needs fixing."),
    ("fix.lay", "가장 넓은 면이 베드에 닿도록 눕혀 보세요.", "Lay the part down on its largest flat face."),
    (
        "fix.lay_rec",
        "추천 1번처럼 넓은 면이 베드에 닿도록 눕혀 보세요.",
        "Lay it down on a wide face, like pick 1.",
    ),
    (
        "fix.reorient",
        "오버행이 적고 바닥이 안정적인 다른 방향으로 돌려 보세요.",
        "Rotate it to an orientation with fewer overhangs and a stable base.",
    ),
    (
        "fix.reorient_rec",
        "추천 1번 방향이 더 안정적입니다. 적용해 보세요.",
        "Pick 1 is a steadier orientation. Try applying it.",
    ),
    (
        "fix.thicken",
        "얇은 벽을 두껍게 고치거나, 더 가는 노즐을 쓰거나, 벽 두께를 노즐 폭의 배수로 맞추세요.",
        "Thicken the thin walls in your CAD model, use a finer nozzle, or make walls a multiple of the nozzle width.",
    ),
    // --- tabs & panes ------------------------------------------------------------------------
    ("tab.result", "결과", "Result"),
    ("tab.orient", "방향", "Orientation"),
    ("tab.settings", "설정", "Settings"),
    (
        "note.heuristic",
        "휴리스틱 사전 점검입니다. 슬라이서가 아니며 출력 성공을 보장하지 않습니다.",
        "A heuristic pre-print check, not a slicer. It cannot guarantee a successful print.",
    ),
    ("stat.contact", "베드 접촉 면적", "Bed contact area"),
    ("stat.contact.sub", "닿는 삼각형 {n}개 · 허용오차 {tol} mm", "{n} touching triangles · tolerance {tol} mm"),
    ("stat.contact.none", "베드에 닿는 면 없음", "no face touches the bed"),
    ("stat.height", "높이", "Height"),
    ("stat.height.sub", "베드(z=0)에서 가장 높은 점까지", "from the bed (z=0) to the highest point"),
    ("stat.tip", "전도 위험 (높이 ÷ 접촉 최소 폭)", "Tip-over (height / narrowest footprint width)"),
    ("stat.tip.sub", "최소 폭 {w} mm · 8 이상 위험, 30 이상 실패 예상", "narrowest width {w} mm · 8+ risky, 30+ likely fail"),
    ("stat.com", "무게중심", "Centre of mass"),
    ("stat.com.in", "접촉면 안쪽", "inside the footprint"),
    ("stat.com.out", "접촉면 밖", "outside the footprint"),
    ("stat.com.in.sub", "여유 {margin} mm · 약 {angle}° 기울면 넘어짐", "margin {margin} mm · tips at about {angle}°"),
    ("stat.com.out.sub", "{dist} mm 벗어남", "{dist} mm outside"),
    ("stat.overhang", "오버행 면적 (수직에서 {deg}° 초과)", "Overhang area (beyond {deg}° from vertical)"),
    ("stat.overhang.sub", "표면의 {pct}%", "{pct}% of the surface"),
    ("stat.support", "지지대 추정", "Estimated support"),
    ("stat.support.sub", "부품 부피 대비 · 지지대 약 {v} mm³", "of the part volume · about {v} mm³ of support"),
    ("stat.thin", "얇은 영역 (< {n} mm)", "Thin regions (< {n} mm)"),
    ("stat.thin.sub", "가장 얇은 곳 {t} mm · 근사값", "thinnest {t} mm · approximate"),
    ("stat.thin.none", "발견되지 않음 · 근사값", "none found · approximate"),
    ("stat.thin.wait", "계산 중…", "calculating…"),
    ("stat.model", "모델", "Model"),
    ("stat.model.sub", "크기 {size} mm · 부피 {vol} mm³", "size {size} mm · volume {vol} mm³"),
    ("stat.model.open", "닫힌 메쉬가 아니라 부피와 무게중심은 근사값입니다", "not a closed mesh, so volume and centre of mass are approximate"),
    ("stat.model.fixed", "뒤집힌 면 방향을 바로잡았습니다", "inverted face winding was corrected"),
    ("stat.model.dropped", "잘못된 삼각형 {n}개를 건너뜀", "{n} invalid triangles skipped"),
    // --- orientation tab ---------------------------------------------------------------------
    ("orient.rotate", "90° 회전 (월드 축 기준)", "Rotate 90° (world axes)"),
    ("orient.fine", "미세 조정", "Fine tune"),
    ("orient.pick", "면을 골라 눕히기", "Lay a face down"),
    ("orient.reset", "처음 방향", "Original orientation"),
    ("orient.recs", "추천 방향 TOP 3", "Recommended orientations (top 3)"),
    ("orient.compare", "A와 비교", "Compare with A"),
    ("search.run", "방향 탐색 중… {pct}%", "Searching orientations… {pct}%"),
    ("search.run.big", "큰 모델이라 단순화해서 탐색 후 정밀 검증 중… {pct}%", "Large model: coarse search, then a precise check… {pct}%"),
    ("search.done", "방향 {n}개를 평가했습니다", "{n} orientations evaluated"),
    ("search.few", "나머지 방향은 가망이 없어 숨겼습니다", "The remaining orientations are hopeless and are hidden"),
    ("search.none", "추천할 만한 방향을 찾지 못했습니다", "No worthwhile orientation found"),
    ("rec.rank", "추천 {n}", "Pick {n}"),
    ("rec.score", "점수 {n}", "score {n}"),
    ("rec.stats", "접촉 {c} mm² · 높이 {h} mm · 지지대 {s}%", "contact {c} mm² · height {h} mm · support {s}%"),
    ("rec.current", "현재 방향", "current"),
    ("rec.apply", "적용", "Apply"),
    ("rec.same", "추천 {n}과 같은 수치 (대칭인 면)", "Same numbers as pick {n} (a symmetric face)"),
    ("cmp.pin", "A로 고정", "Pin as A"),
    ("cmp.apply", "A 적용", "Apply A"),
    ("cmp.unpin", "A 해제", "Unpin A"),
    (
        "cmp.empty",
        "지금 방향을 A로 고정해 두면 다른 방향과 표로 비교할 수 있습니다.",
        "Pin the current orientation as A to compare it with another one in a table.",
    ),
    ("cmp.item", "항목", "Item"),
    ("cmp.a", "A", "A"),
    ("cmp.now", "지금", "Now"),
    ("cmp.change", "변화", "Change"),
    ("cmp.verdict", "판정", "Verdict"),
    ("cmp.score", "점수", "Score"),
    ("cmp.contact", "접촉 면적 (mm²)", "Contact (mm²)"),
    ("cmp.height", "높이 (mm)", "Height (mm)"),
    ("cmp.tip", "전도 비율", "Tip-over ratio"),
    ("cmp.com", "무게중심", "Centre of mass"),
    ("cmp.com.in", "안쪽", "inside"),
    ("cmp.com.out", "바깥", "outside"),
    ("cmp.overhang", "오버행 (mm²)", "Overhang (mm²)"),
    ("cmp.support", "지지대 (%)", "Support (%)"),
    ("cmp.thin", "얇은 영역 (%)", "Thin (%)"),
    ("cmp.same", "같음", "same"),
    ("cmp.new", "새로 생김", "new"),
    ("cmp.gone", "없어짐", "gone"),
    // --- settings tab ------------------------------------------------------------------------
    ("set.nozzle", "노즐 지름", "Nozzle width"),
    ("set.tol", "베드 접촉 허용오차", "Bed contact tolerance"),
    ("set.overhang", "오버행 임계각 (수직 기준)", "Overhang critical angle (from vertical)"),
    ("set.fit", "화면에 맞추기", "Fit view"),
    ("set.about.title", "알아 두세요", "Good to know"),
    (
        "set.about.text",
        "orient-check는 브라우저 안에서만 계산하는 휴리스틱 검사기입니다. 얇은 벽은 수평 슬라이스와 광선 투사로 근사하며, 슬라이서처럼 경로나 지지대를 만들지 않습니다. 파일은 서버로 전송되지 않습니다.",
        "orient-check is a heuristic checker that computes entirely in your browser. Thin walls are approximated with horizontal slices and ray casts, and it does not plan toolpaths or supports like a slicer. Your file is never uploaded.",
    ),
    // --- messages ----------------------------------------------------------------------------
    ("err.load", "파일을 읽을 수 없습니다", "Could not read the file"),
    ("err.empty", "이 파일에는 쓸 수 있는 삼각형이 없습니다", "This file has no usable triangles"),
    ("err.stl", "STL 파일을 읽을 수 없습니다 (손상되었거나 삼각형이 없습니다)", "Could not read this STL file (damaged, or it has no triangles)"),
    ("err.3mf", "3MF 파일을 읽을 수 없습니다 (지원하지 않는 형식이거나 메쉬가 없습니다)", "Could not read this 3MF file (unsupported, or it has no mesh)"),
    ("err.big", "삼각형이 너무 많습니다 (최대 {n}개)", "Too many triangles (limit {n})"),
    (
        "err.webgl",
        "WebGL2를 쓸 수 없어 3D 화면은 꺼졌습니다. 분석 결과는 그대로 볼 수 있습니다.",
        "WebGL2 is not available, so the 3D view is off. The analysis still works.",
    ),
    ("err.png", "PNG를 만들지 못했습니다", "Could not create the PNG"),
    ("err.nofile", "STL 또는 3MF 파일을 선택해 주세요", "Please choose an STL or 3MF file"),
    ("msg.reading", "파일을 읽는 중…", "Reading the file…"),
    ("msg.pinned", "지금 방향을 A로 고정했습니다", "Current orientation pinned as A"),
    ("msg.applied", "추천 {n}을 적용했습니다", "Applied pick {n}"),
    ("msg.png", "PNG를 저장했습니다", "PNG saved"),
    ("msg.nohit", "모델 위를 클릭해 주세요", "Click on the model"),
    ("msg.facedown", "선택한 면을 베드에 놓았습니다", "Placed the chosen face on the bed"),
    ("msg.context", "그래픽 컨텍스트를 잃었습니다. 복구를 기다리는 중…", "Graphics context lost. Waiting for it to come back…"),
    // --- PNG report --------------------------------------------------------------------------
    ("png.title", "출력 전 방향 검사 결과", "Pre-print orientation report"),
    ("png.tip", "전도 위험 (높이 ÷ 폭)", "Tip-over (h / w)"),
    ("png.overhang", "오버행 면적 ({deg}° 초과)", "Overhang area (> {deg}°)"),
    ("png.footer", "orient-check · 휴리스틱 사전 점검 (슬라이서 아님)", "orient-check · heuristic pre-print check (not a slicer)"),
    ("png.pinned", "A로 고정한 방향과 비교", "Compared with the pinned orientation A"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::samples;

    /// Every double-quoted string literal in a piece of source text (escapes skipped).
    fn literals(src: &str) -> Vec<String> {
        let b: Vec<char> = src.chars().collect();
        let mut out = Vec::new();
        let mut i = 0;
        while i < b.len() {
            if b[i] == '"' {
                let mut s = String::new();
                i += 1;
                while i < b.len() && b[i] != '"' {
                    if b[i] == '\\' && i + 1 < b.len() {
                        s.push(b[i]);
                        i += 1;
                    }
                    s.push(b[i]);
                    i += 1;
                }
                out.push(s);
            }
            i += 1;
        }
        out
    }

    fn looks_like_key(s: &str) -> bool {
        let mut parts = s.split('.');
        let first = parts.next().unwrap_or("");
        let ok = |p: &str| !p.is_empty() && p.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
        ok(first) && first.chars().next().map_or(false, |c| c.is_ascii_lowercase()) && parts.clone().count() >= 1 && parts.all(ok)
    }

    fn attr_values(html: &str, attr: &str) -> Vec<String> {
        let needle = format!("{}=\"", attr);
        let mut out = Vec::new();
        let mut rest = html;
        while let Some(p) = rest.find(&needle) {
            let tail = &rest[p + needle.len()..];
            let end = tail.find('"').unwrap_or(tail.len());
            out.push(tail[..end].to_string());
            rest = &tail[end..];
        }
        out
    }

    fn known(key: &str) -> bool {
        TABLE.iter().any(|(k, _, _)| *k == key)
    }

    #[test]
    fn table_keys_are_unique_and_translated_both_ways() {
        for (i, (k, ko, en)) in TABLE.iter().enumerate() {
            assert!(looks_like_key(k), "odd key {}", k);
            assert!(!ko.is_empty() && !en.is_empty(), "missing text for {}", k);
            assert!(TABLE.iter().skip(i + 1).all(|(k2, _, _)| k2 != k), "duplicate key {}", k);
            // placeholders must be identical in both languages
            let holes = |s: &str| {
                let mut v: Vec<String> = s.split('{').skip(1).filter_map(|p| p.split('}').next()).map(|x| x.to_string()).collect();
                v.sort();
                v
            };
            assert_eq!(holes(ko), holes(en), "placeholder mismatch in {}", k);
        }
    }

    #[test]
    fn every_key_used_by_the_page_exists() {
        let html = include_str!("../index.html");
        let mut n = 0;
        for attr in ["data-i18n", "data-i18n-title"] {
            for key in attr_values(html, attr) {
                assert!(known(&key), "index.html uses unknown key {}", key);
                n += 1;
            }
        }
        assert!(n > 30, "expected the page to be translated, found {} keys", n);
    }

    #[test]
    fn every_key_used_by_the_browser_code_exists() {
        let files = [
            ("mod.rs", include_str!("web/mod.rs")),
            ("app.rs", include_str!("web/app.rs")),
            ("dom.rs", include_str!("web/dom.rs")),
            ("gl.rs", include_str!("web/gl.rs")),
            ("png.rs", include_str!("web/png.rs")),
            ("ui.rs", include_str!("web/ui.rs")),
            ("input.rs", include_str!("web/input.rs")),
        ];
        let mut n = 0;
        for (name, src) in files {
            for lit in literals(src) {
                if looks_like_key(&lit) && !lit.starts_with("data.") {
                    if known(&lit) {
                        n += 1;
                    } else if ["style.", "web.", "image.", "text.", "document."].iter().all(|p| !lit.starts_with(p)) && lit.contains('.') && lit.split('.').next().map_or(false, |p| TABLE.iter().any(|(k, _, _)| k.starts_with(&format!("{}.", p)))) {
                        panic!("{} uses unknown key {}", name, lit);
                    }
                }
            }
        }
        assert!(n > 40, "expected many keys in the browser code, found {}", n);
    }

    #[test]
    fn samples_have_a_name_in_both_languages() {
        for k in samples::KEYS {
            let key = format!("sample.{}", k);
            assert!(known(&key), "no name for sample {}", k);
        }
    }

    #[test]
    fn reasons_and_fixes_leave_no_placeholder_behind() {
        let reasons = [
            Reason::Empty,
            Reason::NoContact,
            Reason::TinyContact { area: 0.1, height: 49.0 },
            Reason::TipOver { ratio: 20.0 },
            Reason::NarrowBase { ratio: 0.0004 },
            Reason::ComOutside { dist: 3.2 },
            Reason::Support { share: 120.0 },
            Reason::ThinWalls { fraction: 0.4 },
            Reason::Ok,
        ];
        for lang in [Lang::Ko, Lang::En] {
            for r in &reasons {
                let s = reason_text(lang, r);
                assert!(!s.is_empty() && !s.contains('{') && !s.contains('}'), "{:?} {:?} -> {}", lang, r, s);
            }
            for f in [Fix::None, Fix::LayFlat, Fix::Reorient, Fix::Thicken] {
                for rec in [false, true] {
                    let s = fix_text(lang, f, rec);
                    assert!(!s.is_empty() && !s.contains('{'), "{:?} {:?} -> {}", lang, f, s);
                }
            }
            for l in [Level::Printable, Level::Risky, Level::Fail] {
                assert!(!level_name(lang, l).is_empty());
            }
        }
        assert_eq!(level_name(Lang::Ko, Level::Fail), "실패 예상");
        assert_eq!(level_name(Lang::En, Level::Printable), "Printable");
    }

    #[test]
    fn numbers_are_compact_and_finite_safe() {
        assert_eq!(num(0.0), "0");
        assert_eq!(num(0.1), "0.10");
        assert_eq!(num(49.0), "49.0");
        assert_eq!(num(400.0), "400");
        assert_eq!(num(12345.6), "12,346");
        assert_eq!(num(0.0001), "<0.01");
        assert_eq!(num(f64::NAN), "–");
        assert_eq!(group("1234567"), "1,234,567");
        assert_eq!(group("-1234"), "-1,234");
        assert_eq!(count(200_000), "200,000");
    }

    #[test]
    fn language_codes_round_trip() {
        assert_eq!(Lang::from_code("KO"), Some(Lang::Ko));
        assert_eq!(Lang::from_code("en-US"), Some(Lang::En));
        assert_eq!(Lang::from_code("xx"), None);
        assert_eq!(Lang::Ko.other(), Lang::En);
        assert_eq!(tr(Lang::En, "no.such.key"), "no.such.key");
        assert_eq!(fill("a {x} b {x}", &[("x", "1")]), "a 1 b 1");
    }
}
