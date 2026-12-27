//! Input limits.
//!
//! A document or page body is read entirely into memory before parsing; without
//! a limit, an accidentally included large file (a log, a database dump) would
//! let the process consume all available memory. This number is not a syntax
//! limit, just a gate for "this obviously is not a page": if a larger page is
//! genuinely needed, change it here.
//!
//! Output is not limited — artifact size is determined by the content, and
//! limiting it would only push the problem somewhere harder to explain.

use std::path::Path;

/// Byte limit for a single input (32 MiB).
pub const MAX_SOURCE_BYTES: u64 = 32 * 1024 * 1024;

/// Read a text file, rejecting it if it exceeds the limit.
pub fn read_text(path: &Path) -> Result<String, String> {
    let meta = std::fs::metadata(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    if meta.len() > MAX_SOURCE_BYTES {
        return Err(format!(
            "{} is too large ({} bytes, single-input limit {} bytes)",
            path.display(),
            meta.len(),
            MAX_SOURCE_BYTES
        ));
    }
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    if text.len() as u64 > MAX_SOURCE_BYTES {
        return Err(format!(
            "{} is too large (exceeds the single-input limit of {} bytes)",
            path.display(),
            MAX_SOURCE_BYTES
        ));
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads normally within the limit; rejects anything above it, with the path
    /// included in the error
    #[test]
    fn a_file_over_the_limit_is_refused() {
        let dir = tempfile::tempdir().expect("can create temp dir");
        let small = dir.path().join("small.orionml");
        std::fs::write(&small, "small").expect("can write");
        assert_eq!(read_text(&small).expect("can read"), "small");

        let big = dir.path().join("big.orionml");
        let file = std::fs::File::create(&big).expect("can create");
        file.set_len(MAX_SOURCE_BYTES + 1).expect("can grow");
        let error = read_text(&big).expect_err("should reject");
        assert!(error.contains("big.orionml"), "{error}");
        assert!(error.contains("limit"), "{error}");
    }
}
