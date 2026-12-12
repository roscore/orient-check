//! 3MF import: a tiny ZIP reader plus a tolerant XML scanner for the 3D model part.
//! Supports build items, components (including external model parts), transforms and units.
//! Namespaces are ignored: only local element and attribute names are compared.

use crate::math::Vec3;
use crate::mesh::{Mesh, Tri};
use crate::zip;
use std::collections::HashMap;

const MAX_TRIS: usize = 5_000_000;
const MAX_DEPTH: u32 = 8;

type Affine = [f64; 12];
const IDENTITY: Affine = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];

/// 3MF row-vector convention: [x y z 1] * M.
fn apply(m: &Affine, p: Vec3) -> Vec3 {
    Vec3::new(
        m[0] * p.x + m[3] * p.y + m[6] * p.z + m[9],
        m[1] * p.x + m[4] * p.y + m[7] * p.z + m[10],
        m[2] * p.x + m[5] * p.y + m[8] * p.z + m[11],
    )
}

fn det(m: &Affine) -> f64 {
    m[0] * (m[4] * m[8] - m[5] * m[7]) - m[1] * (m[3] * m[8] - m[5] * m[6]) + m[2] * (m[3] * m[7] - m[4] * m[6])
}

/// The transform that applies `a` first and then `b`.
fn then(a: &Affine, b: &Affine) -> Affine {
    let mut r = [0.0; 12];
    for i in 0..3 {
        for j in 0..3 {
            r[i * 3 + j] = a[i * 3] * b[j] + a[i * 3 + 1] * b[3 + j] + a[i * 3 + 2] * b[6 + j];
        }
    }
    for j in 0..3 {
        r[9 + j] = a[9] * b[j] + a[10] * b[3 + j] + a[11] * b[6 + j] + b[9 + j];
    }
    r
}

fn parse_transform(s: &str) -> Affine {
    let v: Vec<f64> = s.split_ascii_whitespace().filter_map(|t| t.parse::<f64>().ok()).collect();
    if v.len() == 12 && v.iter().all(|x| x.is_finite()) {
        let mut a = [0.0; 12];
        a.copy_from_slice(&v);
        a
    } else {
        IDENTITY
    }
}

// ---------------------------------------------------------------------------------------------
// XML scanning
// ---------------------------------------------------------------------------------------------

struct Tag<'a> {
    name: &'a str,
    closing: bool,
    self_closing: bool,
    attrs: &'a str,
}

fn local(s: &str) -> &str {
    match s.rfind(':') {
        Some(i) => &s[i + 1..],
        None => s,
    }
}

fn scan<'a>(text: &'a str, mut f: impl FnMut(&Tag<'a>)) {
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i..].iter().position(|&c| c == b'<') {
            Some(off) => i += off,
            None => break,
        }
        let rest = &text[i..];
        let skip_to = |open: usize, close: &str| rest[open..].find(close).map(|e| i + open + e + close.len());
        if rest.starts_with("<!--") {
            match skip_to(4, "-->") {
                Some(n) => i = n,
                None => break,
            }
            continue;
        }
        if rest.starts_with("<![CDATA[") {
            match skip_to(9, "]]>") {
                Some(n) => i = n,
                None => break,
            }
            continue;
        }
        if rest.starts_with("<?") {
            match skip_to(2, "?>") {
                Some(n) => i = n,
                None => break,
            }
            continue;
        }
        if rest.starts_with("<!") {
            // DOCTYPE and friends: skip to the closing '>' (honouring one level of [ ... ])
            let mut depth = 0i32;
            let mut j = i + 2;
            while j < b.len() {
                match b[j] {
                    b'[' => depth += 1,
                    b']' => depth -= 1,
                    b'>' if depth <= 0 => break,
                    _ => {}
                }
                j += 1;
            }
            i = j + 1;
            continue;
        }
        let start = i + 1;
        let mut j = start;
        let mut quote = 0u8;
        while j < b.len() {
            let c = b[j];
            if quote != 0 {
                if c == quote {
                    quote = 0;
                }
            } else if c == b'"' || c == b'\'' {
                quote = c;
            } else if c == b'>' {
                break;
            }
            j += 1;
        }
        if j >= b.len() {
            break;
        }
        let mut inner = &text[start..j];
        i = j + 1;
        let closing = inner.starts_with('/');
        if closing {
            inner = &inner[1..];
        }
        let self_closing = inner.ends_with('/');
        if self_closing {
            inner = &inner[..inner.len() - 1];
        }
        let name_end = inner.find(|c: char| c.is_ascii_whitespace()).unwrap_or(inner.len());
        f(&Tag { name: local(&inner[..name_end]), closing, self_closing, attrs: &inner[name_end..] });
    }
}

fn attrs(src: &str) -> impl Iterator<Item = (&str, &str)> {
    let b = src.as_bytes();
    let mut i = 0;
    std::iter::from_fn(move || loop {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() {
            return None;
        }
        let ks = i;
        while i < b.len() && b[i] != b'=' && !b[i].is_ascii_whitespace() {
            i += 1;
        }
        let key = &src[ks..i];
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() || b[i] != b'=' {
            continue;
        }
        i += 1;
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() {
            return None;
        }
        let q = b[i];
        if q != b'"' && q != b'\'' {
            let vs = i;
            while i < b.len() && !b[i].is_ascii_whitespace() {
                i += 1;
            }
            return Some((local(key), &src[vs..i]));
        }
        i += 1;
        let vs = i;
        while i < b.len() && b[i] != q {
            i += 1;
        }
        let val = &src[vs..i.min(b.len())];
        i += 1;
        return Some((local(key), val));
    })
}

fn attr<'a>(src: &'a str, key: &str) -> Option<&'a str> {
    attrs(src).find(|(k, _)| *k == key).map(|(_, v)| v)
}

fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

fn num(src: &str, key: &str) -> f64 {
    attr(src, key).and_then(|s| s.trim().parse::<f64>().ok()).unwrap_or(f64::NAN)
}

fn unit_scale(u: &str) -> f64 {
    match u.trim().to_ascii_lowercase().as_str() {
        "micron" => 0.001,
        "centimeter" => 10.0,
        "meter" => 1000.0,
        "inch" => 25.4,
        "foot" => 304.8,
        _ => 1.0,
    }
}

// ---------------------------------------------------------------------------------------------
// Model structure
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct Object {
    skip: bool,
    verts: Vec<[f64; 3]>,
    tris: Vec<[u32; 3]>,
    comps: Vec<(String, Option<String>, Affine)>,
}

struct Item {
    id: String,
    tf: Affine,
    printable: bool,
}

struct Model {
    scale: f64,
    objects: Vec<(String, Object)>,
    index: HashMap<String, usize>,
    items: Vec<Item>,
}

impl Model {
    fn object(&self, id: &str) -> Option<&Object> {
        self.index.get(id).map(|&i| &self.objects[i].1)
    }
}

fn parse_model(text: &str) -> Model {
    let mut m = Model { scale: 1.0, objects: Vec::new(), index: HashMap::new(), items: Vec::new() };
    let mut cur: Option<(String, Object)> = None;
    let store = |m: &mut Model, id: String, o: Object| {
        m.index.insert(id.clone(), m.objects.len());
        m.objects.push((id, o));
    };
    scan(text, |t| match (t.name, t.closing) {
        ("model", false) => {
            if let Some(u) = attr(t.attrs, "unit") {
                m.scale = unit_scale(u);
            }
        }
        ("object", false) => {
            let id = attr(t.attrs, "id").unwrap_or("").to_string();
            let ty = attr(t.attrs, "type").unwrap_or("model");
            let o = Object { skip: matches!(ty, "support" | "solidsupport" | "surface" | "other"), ..Default::default() };
            if t.self_closing {
                store(&mut m, id, o);
            } else {
                cur = Some((id, o));
            }
        }
        ("object", true) => {
            if let Some((id, o)) = cur.take() {
                store(&mut m, id, o);
            }
        }
        ("vertex", false) => {
            if let Some((_, o)) = cur.as_mut() {
                o.verts.push([num(t.attrs, "x"), num(t.attrs, "y"), num(t.attrs, "z")]);
            }
        }
        ("triangle", false) => {
            if let Some((_, o)) = cur.as_mut() {
                let ix = |k: &str| attr(t.attrs, k).and_then(|s| s.trim().parse::<u32>().ok()).unwrap_or(u32::MAX);
                o.tris.push([ix("v1"), ix("v2"), ix("v3")]);
            }
        }
        ("component", false) => {
            if let Some((_, o)) = cur.as_mut() {
                let id = attr(t.attrs, "objectid").unwrap_or("").to_string();
                let path = attr(t.attrs, "path").map(unescape);
                let tf = attr(t.attrs, "transform").map(parse_transform).unwrap_or(IDENTITY);
                o.comps.push((id, path, tf));
            }
        }
        ("item", false) => {
            let id = attr(t.attrs, "objectid").unwrap_or("").to_string();
            let tf = attr(t.attrs, "transform").map(parse_transform).unwrap_or(IDENTITY);
            let printable = attr(t.attrs, "printable").map_or(true, |v| v.trim() != "0");
            m.items.push(Item { id, tf, printable });
        }
        _ => {}
    });
    m
}

fn norm(name: &str) -> String {
    name.trim_start_matches('/').to_ascii_lowercase()
}

fn find_main_model(bytes: &[u8], list: &[zip::Entry]) -> Result<String, String> {
    if let Ok(rels) = zip::read_named(bytes, list, "_rels/.rels") {
        let text = String::from_utf8_lossy(&rels).into_owned();
        let mut target = None;
        scan(&text, |t| {
            if t.name == "Relationship" && !t.closing && target.is_none() {
                let ty = attr(t.attrs, "Type").unwrap_or("");
                if ty.to_ascii_lowercase().ends_with("3dmodel") {
                    target = attr(t.attrs, "Target").map(|s| norm(&unescape(s)));
                }
            }
        });
        if let Some(t) = target {
            if list.iter().any(|e| norm(&e.name) == t) {
                return Ok(t);
            }
        }
    }
    let models: Vec<String> = list.iter().map(|e| norm(&e.name)).filter(|n| n.ends_with(".model")).collect();
    if models.iter().any(|n| n == "3d/3dmodel.model") {
        return Ok("3d/3dmodel.model".into());
    }
    models
        .iter()
        .filter(|n| n.starts_with("3d/"))
        .min_by_key(|n| n.len())
        .or_else(|| models.iter().min_by_key(|n| n.len()))
        .cloned()
        .ok_or_else(|| "no 3D model part found in the 3MF".to_string())
}

struct Ctx<'a> {
    models: &'a HashMap<String, Model>,
    scale: f64,
    out: Vec<Tri>,
}

fn emit(ctx: &mut Ctx, key: &str, id: &str, acc: &Affine, depth: u32) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Ok(());
    }
    let models = ctx.models;
    let obj = match models.get(key).and_then(|m| m.object(id)) {
        Some(o) if !o.skip => o,
        _ => return Ok(()),
    };
    if !obj.tris.is_empty() {
        let mirror = det(acc) < 0.0;
        let verts: Vec<Vec3> = obj.verts.iter().map(|v| apply(acc, Vec3::new(v[0], v[1], v[2])) * ctx.scale).collect();
        for t in &obj.tris {
            let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
            if a >= verts.len() || b >= verts.len() || c >= verts.len() {
                continue;
            }
            ctx.out.push(if mirror { [verts[a], verts[c], verts[b]] } else { [verts[a], verts[b], verts[c]] });
        }
        if ctx.out.len() > MAX_TRIS {
            return Err("the 3MF has too many triangles".into());
        }
    }
    for (cid, path, tf) in &obj.comps {
        let child_key = match path {
            Some(p) => norm(p),
            None => key.to_string(),
        };
        emit(ctx, &child_key, cid, &then(tf, acc), depth + 1)?;
    }
    Ok(())
}

/// Parse a 3MF package into one merged mesh in millimetres.
pub fn parse(bytes: &[u8]) -> Result<Mesh, String> {
    let list = zip::entries(bytes)?;
    let main_key = find_main_model(bytes, &list)?;
    let mut models: HashMap<String, Model> = HashMap::new();
    for e in list.iter().filter(|e| norm(&e.name).ends_with(".model")) {
        let data = zip::extract(bytes, e)?;
        let text = String::from_utf8_lossy(&data);
        models.insert(norm(&e.name), parse_model(&text));
    }
    let main = models.get(&main_key).ok_or("main model part missing")?;
    let scale = main.scale;
    let mut ctx = Ctx { models: &models, scale, out: Vec::new() };
    let mut any_item = false;
    for it in main.items.iter().filter(|i| i.printable) {
        any_item = true;
        emit(&mut ctx, &main_key, &it.id, &it.tf, 0)?;
    }
    if !any_item {
        // no build section: take every solid object of the main part as it is
        let ids: Vec<String> = main.objects.iter().filter(|(_, o)| !o.tris.is_empty()).map(|(id, _)| id.clone()).collect();
        for id in ids {
            emit(&mut ctx, &main_key, &id, &IDENTITY, 0)?;
        }
    }
    if ctx.out.is_empty() {
        return Err("the 3MF contains no mesh data".into());
    }
    Ok(Mesh::new(ctx.out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Prepared;
    use crate::samples;
    use crate::zip::testutil;

    /// A cube as 3MF model XML (8 vertices, 12 triangles) with the given object id.
    fn cube_object(id: u32, size: f64) -> String {
        let v = [
            (0.0, 0.0, 0.0),
            (1.0, 0.0, 0.0),
            (1.0, 1.0, 0.0),
            (0.0, 1.0, 0.0),
            (0.0, 0.0, 1.0),
            (1.0, 0.0, 1.0),
            (1.0, 1.0, 1.0),
            (0.0, 1.0, 1.0),
        ];
        let t = [
            (0, 2, 1),
            (0, 3, 2),
            (4, 5, 6),
            (4, 6, 7),
            (0, 1, 5),
            (0, 5, 4),
            (1, 2, 6),
            (1, 6, 5),
            (2, 3, 7),
            (2, 7, 6),
            (3, 0, 4),
            (3, 4, 7),
        ];
        let mut s = format!("<object id=\"{id}\" type=\"model\"><mesh><vertices>");
        for p in v {
            s += &format!("<vertex x=\"{}\" y=\"{}\" z=\"{}\"/>", p.0 * size, p.1 * size, p.2 * size);
        }
        s += "</vertices><triangles>";
        for q in t {
            s += &format!("<triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>", q.0, q.1, q.2);
        }
        s += "</triangles></mesh></object>";
        s
    }

    const RELS: &str = "<?xml version=\"1.0\"?><Relationships><Relationship Target=\"/3D/3dmodel.model\" Id=\"rel0\" Type=\"model-3dmodel\"/></Relationships>";

    fn package(model: &str, deflate: bool) -> Vec<u8> {
        testutil::build(
            &[("[Content_Types].xml", b"<Types/>"), ("_rels/.rels", RELS.as_bytes()), ("3D/3dmodel.model", model.as_bytes())],
            deflate,
        )
    }

    #[test]
    fn parses_a_generated_stored_package_and_the_deflated_twin() {
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><!-- made by a test --><model unit=\"millimeter\"><resources>{}</resources><build><item objectid=\"1\" transform=\"1 0 0 0 1 0 0 0 1 5 6 7\"/></build></model>",
            cube_object(1, 10.0)
        );
        for deflate in [false, true] {
            let m = parse(&package(&xml, deflate)).unwrap();
            assert_eq!(m.len(), 12);
            let p = Prepared::new(&m);
            assert!(p.closed && !p.flipped, "deflate={deflate}");
            assert!((p.volume - 1000.0).abs() < 1e-9);
            assert!((p.bounds.min - Vec3::new(5.0, 6.0, 7.0)).len() < 1e-9);
            assert!((p.bounds.max - Vec3::new(15.0, 16.0, 17.0)).len() < 1e-9);
        }
    }

    #[test]
    fn components_units_and_mirroring_are_applied() {
        // object 2 = component of object 1, scaled x2 and moved; unit is centimetre; item mirrors X
        let xml = format!(
            "<model unit=\"centimeter\"><resources>{}<object id=\"2\"><components><component objectid=\"1\" transform=\"2 0 0 0 2 0 0 0 2 1 0 0\"/></components></object></resources><build><item objectid=\"2\" transform=\"-1 0 0 0 1 0 0 0 1 0 0 0\"/></build></model>",
            cube_object(1, 1.0)
        );
        let m = parse(&package(&xml, true)).unwrap();
        let p = Prepared::new(&m);
        // 1 cm cube scaled by 2 -> 2 cm = 20 mm; X from [1,3] cm mirrored to [-3,-1] cm
        assert!((p.volume - 8000.0).abs() < 1e-6);
        assert!((p.bounds.min.x + 30.0).abs() < 1e-9 && (p.bounds.max.x + 10.0).abs() < 1e-9);
        assert!(p.closed && !p.flipped, "mirroring must reverse the winding so normals stay outward");
    }

    #[test]
    fn support_objects_and_unprintable_items_are_skipped_and_prefixes_ignored() {
        let body = cube_object(1, 2.0).replace("<object ", "<m:object ").replace("</object>", "</m:object>");
        let support = cube_object(2, 50.0).replace("type=\"model\"", "type=\"support\"");
        let xml = format!(
            "<m:model><m:resources>{body}{support}</m:resources><m:build><m:item objectid=\"1\"/><m:item objectid=\"2\"/><m:item objectid=\"1\" printable=\"0\"/></m:build></m:model>"
        );
        let m = parse(&package(&xml, false)).unwrap();
        assert_eq!(m.len(), 12, "only the one printable model item");
        let p = Prepared::new(&m);
        assert!((p.volume - 8.0).abs() < 1e-9);
    }

    #[test]
    fn without_a_build_section_all_objects_are_merged_and_garbage_is_rejected() {
        let xml = format!("<model><resources>{}{}</resources></model>", cube_object(1, 1.0), cube_object(2, 3.0));
        assert_eq!(parse(&package(&xml, false)).unwrap().len(), 24);
        assert!(parse(&package("<model><resources/></model>", false)).is_err());
        assert!(parse(b"PK\x03\x04 not really a zip").is_err());
        let no_model = testutil::build(&[("readme.txt", b"hi")], false);
        assert!(parse(&no_model).is_err());
        // a stored STL-like mesh round trip through the sample generator keeps the triangle count
        let s = samples::cube();
        let mut xml = String::from("<model><resources><object id=\"1\"><mesh><vertices>");
        let mut tris = String::new();
        for (i, t) in s.tris.iter().enumerate() {
            for v in t {
                xml += &format!("<vertex x=\"{}\" y=\"{}\" z=\"{}\"/>", v.x, v.y, v.z);
            }
            tris += &format!("<triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>", i * 3, i * 3 + 1, i * 3 + 2);
        }
        xml += &format!("</vertices><triangles>{tris}</triangles></mesh></object></resources><build><item objectid=\"1\"/></build></model>");
        let m = parse(&package(&xml, true)).unwrap();
        assert_eq!(m.len(), s.len());
        assert!(Prepared::new(&m).closed);
    }
}
