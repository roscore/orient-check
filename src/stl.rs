//! STL import (binary and ASCII) and writers used by the tests.

use crate::math::Vec3;
use crate::mesh::{Mesh, Tri};

/// Parse an STL file. Binary is recognised by the exact size rule (84 + 50 * n); otherwise ASCII
/// when the file starts with "solid"; otherwise a truncated binary file is accepted as far as it goes.
pub fn parse(bytes: &[u8]) -> Result<Mesh, String> {
    if bytes.len() < 20 {
        return Err("file too small for an STL".into());
    }
    if bytes.len() >= 84 {
        let n = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
        if n.checked_mul(50).and_then(|v| v.checked_add(84)) == Some(bytes.len()) {
            return parse_binary(bytes, n);
        }
    }
    let head = bytes.iter().take(256).copied().skip_while(|b| b.is_ascii_whitespace() || *b == 0xEF || *b == 0xBB || *b == 0xBF);
    let head: Vec<u8> = head.take(5).collect();
    if head.eq_ignore_ascii_case(b"solid") {
        if let Ok(m) = parse_ascii(bytes) {
            return Ok(m);
        }
    }
    if bytes.len() > 84 {
        let n = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
        let avail = (bytes.len() - 84) / 50;
        let n = n.min(avail);
        if n > 0 {
            return parse_binary(bytes, n);
        }
    }
    Err("not a readable STL (no triangles found)".into())
}

fn parse_binary(bytes: &[u8], n: usize) -> Result<Mesh, String> {
    let mut tris: Vec<Tri> = Vec::with_capacity(n);
    let f = |o: usize| f32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]) as f64;
    for i in 0..n {
        let base = 84 + i * 50 + 12;
        let v = |k: usize| Vec3::new(f(base + k * 12), f(base + k * 12 + 4), f(base + k * 12 + 8));
        tris.push([v(0), v(1), v(2)]);
    }
    if tris.is_empty() {
        return Err("binary STL without triangles".into());
    }
    Ok(Mesh::new(tris))
}

fn parse_ascii(bytes: &[u8]) -> Result<Mesh, String> {
    let text = String::from_utf8_lossy(bytes);
    let mut it = text.split_ascii_whitespace();
    let mut verts: Vec<Vec3> = Vec::new();
    while let Some(tok) = it.next() {
        if tok.eq_ignore_ascii_case("vertex") {
            let mut c = [0.0f64; 3];
            for slot in c.iter_mut() {
                let s = it.next().ok_or("truncated vertex")?;
                *slot = s.parse::<f64>().map_err(|_| format!("bad number '{s}'"))?;
            }
            verts.push(Vec3::new(c[0], c[1], c[2]));
        }
    }
    let tris: Vec<Tri> = verts.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
    if tris.is_empty() {
        return Err("ASCII STL without facets".into());
    }
    Ok(Mesh::new(tris))
}

/// Binary STL writer (float32 coordinates).
pub fn write_binary(mesh: &Mesh) -> Vec<u8> {
    let mut out = vec![0u8; 80];
    out.extend_from_slice(&(mesh.tris.len() as u32).to_le_bytes());
    for t in &mesh.tris {
        let n = (t[1] - t[0]).cross(t[2] - t[0]).normalized().unwrap_or(Vec3::ZERO);
        for v in [n, t[0], t[1], t[2]] {
            for c in [v.x, v.y, v.z] {
                out.extend_from_slice(&(c as f32).to_le_bytes());
            }
        }
        out.extend_from_slice(&[0, 0]);
    }
    out
}

/// ASCII STL writer.
pub fn write_ascii(mesh: &Mesh, name: &str) -> String {
    let mut s = format!("solid {name}\n");
    for t in &mesh.tris {
        let n = (t[1] - t[0]).cross(t[2] - t[0]).normalized().unwrap_or(Vec3::ZERO);
        s.push_str(&format!("  facet normal {} {} {}\n    outer loop\n", n.x, n.y, n.z));
        for v in t {
            s.push_str(&format!("      vertex {} {} {}\n", v.x, v.y, v.z));
        }
        s.push_str("    endloop\n  endfacet\n");
    }
    s.push_str(&format!("endsolid {name}\n"));
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::samples;

    fn same(a: &Mesh, b: &Mesh, eps: f64) {
        assert_eq!(a.tris.len(), b.tris.len());
        for (x, y) in a.tris.iter().zip(&b.tris) {
            for k in 0..3 {
                assert!((x[k] - y[k]).len() <= eps, "{:?} vs {:?}", x[k], y[k]);
            }
        }
    }

    #[test]
    fn binary_and_ascii_round_trip() {
        let m = samples::r28_like();
        let bin = write_binary(&m);
        assert_eq!(bin.len(), 84 + 50 * m.len());
        same(&m, &parse(&bin).unwrap(), 1e-4);

        let asc = write_ascii(&m, "r28");
        same(&m, &parse(asc.as_bytes()).unwrap(), 1e-12);
        // uppercase keywords and CRLF line endings are fine too
        let shouty = asc.replace("vertex", "VERTEX").replace('\n', "\r\n");
        same(&m, &parse(shouty.as_bytes()).unwrap(), 1e-12);
    }

    #[test]
    fn binary_header_starting_with_solid_is_still_binary() {
        let m = samples::cuboid(Vec3::ZERO, Vec3::new(1.0, 2.0, 3.0));
        let mut bin = write_binary(&m);
        bin[..5].copy_from_slice(b"solid");
        same(&m, &parse(&bin).unwrap(), 1e-6);
    }

    #[test]
    fn truncated_and_garbage_input_is_rejected_or_tolerated_without_panic() {
        let m = samples::cuboid(Vec3::ZERO, Vec3::new(1.0, 2.0, 3.0));
        let mut bin = write_binary(&m);
        bin.truncate(bin.len() - 70); // lose one and a bit triangles
        let part = parse(&bin).unwrap();
        assert_eq!(part.len(), 10);
        assert!(parse(&[]).is_err());
        assert!(parse(b"hello world, this is not a model at all").is_err());
        assert!(parse(b"solid x\n facet normal 0 0 0\n vertex 1 2 abc\n").is_err());
    }
}
