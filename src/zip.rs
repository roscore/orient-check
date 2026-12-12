//! A very small ZIP reader: stored and deflate entries, no encryption, no ZIP64.

const MAX_ENTRY_BYTES: usize = 256 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    method: u16,
    flags: u16,
    comp_size: usize,
    size: usize,
    offset: usize,
}

fn u16le(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes([*b.get(o)?, *b.get(o + 1)?]))
}
fn u32le(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes([*b.get(o)?, *b.get(o + 1)?, *b.get(o + 2)?, *b.get(o + 3)?]))
}

pub fn looks_like_zip(bytes: &[u8]) -> bool {
    bytes.len() >= 4 && &bytes[..2] == b"PK" && (bytes[2] == 3 || bytes[2] == 5)
}

/// Read the central directory.
pub fn entries(bytes: &[u8]) -> Result<Vec<Entry>, String> {
    if bytes.len() < 22 {
        return Err("not a ZIP archive".into());
    }
    let lo = bytes.len().saturating_sub(22 + 65535);
    let mut eocd = None;
    let mut i = bytes.len() - 22;
    loop {
        if bytes[i..i + 4] == [0x50, 0x4b, 0x05, 0x06] {
            eocd = Some(i);
            break;
        }
        if i == lo {
            break;
        }
        i -= 1;
    }
    let e = eocd.ok_or("ZIP end record not found")?;
    let count = u16le(bytes, e + 10).ok_or("truncated ZIP")? as usize;
    let cd_size = u32le(bytes, e + 12).ok_or("truncated ZIP")?;
    let cd_off = u32le(bytes, e + 16).ok_or("truncated ZIP")?;
    if count == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_off == 0xFFFF_FFFF {
        return Err("ZIP64 archives are not supported".into());
    }
    let mut pos = cd_off as usize;
    let mut out = Vec::with_capacity(count.min(4096));
    for _ in 0..count {
        if u32le(bytes, pos) != Some(0x0201_4b50) {
            return Err("bad ZIP central directory".into());
        }
        let flags = u16le(bytes, pos + 8).ok_or("truncated ZIP")?;
        let method = u16le(bytes, pos + 10).ok_or("truncated ZIP")?;
        let comp_size = u32le(bytes, pos + 20).ok_or("truncated ZIP")?;
        let size = u32le(bytes, pos + 24).ok_or("truncated ZIP")?;
        let nlen = u16le(bytes, pos + 28).ok_or("truncated ZIP")? as usize;
        let xlen = u16le(bytes, pos + 30).ok_or("truncated ZIP")? as usize;
        let clen = u16le(bytes, pos + 32).ok_or("truncated ZIP")? as usize;
        let offset = u32le(bytes, pos + 42).ok_or("truncated ZIP")?;
        let raw = bytes.get(pos + 46..pos + 46 + nlen).ok_or("truncated ZIP")?;
        if comp_size == 0xFFFF_FFFF || size == 0xFFFF_FFFF || offset == 0xFFFF_FFFF {
            return Err("ZIP64 archives are not supported".into());
        }
        out.push(Entry {
            name: String::from_utf8_lossy(raw).into_owned(),
            method,
            flags,
            comp_size: comp_size as usize,
            size: size as usize,
            offset: offset as usize,
        });
        pos += 46 + nlen + xlen + clen;
    }
    Ok(out)
}

/// Decompress one entry.
pub fn extract(bytes: &[u8], e: &Entry) -> Result<Vec<u8>, String> {
    if e.flags & 1 != 0 {
        return Err("encrypted ZIP entries are not supported".into());
    }
    if e.size > MAX_ENTRY_BYTES || e.comp_size > MAX_ENTRY_BYTES {
        return Err("ZIP entry is too large".into());
    }
    if u32le(bytes, e.offset) != Some(0x0403_4b50) {
        return Err("bad ZIP local header".into());
    }
    let nlen = u16le(bytes, e.offset + 26).ok_or("truncated ZIP")? as usize;
    let xlen = u16le(bytes, e.offset + 28).ok_or("truncated ZIP")? as usize;
    let start = e.offset + 30 + nlen + xlen;
    let data = bytes.get(start..start + e.comp_size).ok_or("truncated ZIP entry")?;
    match e.method {
        0 => Ok(data.to_vec()),
        8 => miniz_oxide::inflate::decompress_to_vec_with_limit(data, MAX_ENTRY_BYTES)
            .map_err(|err| format!("deflate error: {:?}", err.status)),
        m => Err(format!("unsupported ZIP compression method {m}")),
    }
}

/// Convenience: find an entry by case-insensitive name and extract it.
pub fn read_named(bytes: &[u8], list: &[Entry], name: &str) -> Result<Vec<u8>, String> {
    let want = name.trim_start_matches('/').to_ascii_lowercase();
    let e = list
        .iter()
        .find(|e| e.name.trim_start_matches('/').to_ascii_lowercase() == want)
        .ok_or_else(|| format!("'{name}' not found in archive"))?;
    extract(bytes, e)
}

#[cfg(test)]
pub mod testutil {
    pub fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in data {
            crc ^= b as u32;
            for _ in 0..8 {
                crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            }
        }
        !crc
    }

    /// Build a ZIP archive (all entries stored, or all deflated).
    pub fn build(files: &[(&str, &[u8])], deflate: bool) -> Vec<u8> {
        let mut out: Vec<u8> = Vec::new();
        let mut central: Vec<u8> = Vec::new();
        for (name, data) in files {
            let (method, payload): (u16, Vec<u8>) = if deflate {
                (8, miniz_oxide::deflate::compress_to_vec(data, 6))
            } else {
                (0, data.to_vec())
            };
            let crc = crc32(data);
            let offset = out.len() as u32;
            out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&method.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0x21u16.to_le_bytes());
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&payload);

            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&method.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0x21u16.to_le_bytes());
            central.extend_from_slice(&crc.to_le_bytes());
            central.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            central.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(name.len() as u16).to_le_bytes());
            central.extend_from_slice(&[0u8; 12]);
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
        }
        let cd_off = out.len() as u32;
        out.extend_from_slice(&central);
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&[0u8; 4]);
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(central.len() as u32).to_le_bytes());
        out.extend_from_slice(&cd_off.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_and_deflated_entries_round_trip() {
        let big: Vec<u8> = (0..20000u32).flat_map(|i| format!("<v x=\"{}\"/>", i % 97).into_bytes()).collect();
        let files: [(&str, &[u8]); 3] = [("a.txt", b"hello"), ("dir/b.bin", &big), ("empty", b"")];
        for deflate in [false, true] {
            let z = testutil::build(&files, deflate);
            assert!(looks_like_zip(&z));
            let list = entries(&z).unwrap();
            assert_eq!(list.len(), 3);
            for (name, data) in files {
                assert_eq!(read_named(&z, &list, name).unwrap(), data, "{name} deflate={deflate}");
            }
            assert!(read_named(&z, &list, "missing").is_err());
        }
    }

    #[test]
    fn corrupt_archives_fail_cleanly() {
        let z = testutil::build(&[("a", b"abc")], false);
        assert!(entries(&z[..10]).is_err());
        assert!(entries(&[0u8; 100]).is_err());
        let mut bad = z.clone();
        let last = bad.len() - 6; // central directory offset inside the end record
        bad[last] = 0xF0;
        assert!(entries(&bad).is_err());
        let mut enc = z.clone();
        let list = entries(&enc).unwrap();
        enc[6] |= 1; // set the encryption flag in the local header
        let mut e0 = list[0].clone();
        e0.flags = 1;
        assert!(extract(&enc, &e0).is_err());
    }
}
