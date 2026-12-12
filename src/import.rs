//! Format sniffing for dropped files: 3MF (a ZIP package) or STL (binary or ASCII).

use crate::mesh::Mesh;
use crate::{stl, threemf, zip};
use std::fmt;

/// Which kind of file was rejected; the UI turns it into a message in the user's language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Stl,
    ThreeMf,
}

/// Why a file could not be read: the format that was tried plus the parser's own (English) detail.
#[derive(Clone, Debug)]
pub struct ImportError {
    pub kind: Kind,
    pub detail: String,
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.detail)
    }
}

pub fn load(bytes: &[u8]) -> Result<Mesh, ImportError> {
    if zip::looks_like_zip(bytes) {
        threemf::parse(bytes).map_err(|detail| ImportError { kind: Kind::ThreeMf, detail })
    } else {
        stl::parse(bytes).map_err(|detail| ImportError { kind: Kind::Stl, detail })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::samples;

    #[test]
    fn dispatches_on_content_not_on_names() {
        let m = samples::plate();
        assert_eq!(load(&stl::write_binary(&m)).unwrap().len(), 12);
        assert_eq!(load(stl::write_ascii(&m, "p").as_bytes()).unwrap().len(), 12);
        assert!(load(b"PK\x03\x04garbage").is_err());
        assert!(load(b"").is_err());
    }

    #[test]
    fn errors_say_which_format_failed() {
        assert_eq!(load(b"PK\x03\x04garbage").unwrap_err().kind, Kind::ThreeMf);
        assert_eq!(load(b"").unwrap_err().kind, Kind::Stl);
        assert_eq!(load(&[1, 2, 3, 4, 5]).unwrap_err().kind, Kind::Stl);
        assert!(!load(b"").unwrap_err().to_string().is_empty());
    }
}
