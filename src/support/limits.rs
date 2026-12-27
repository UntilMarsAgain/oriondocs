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
    let meta =
        std::fs::metadata(path).map_err(|error| format!("读不了 {}：{error}", path.display()))?;
    if meta.len() > MAX_SOURCE_BYTES {
        return Err(format!(
            "{} 太大了（{} 字节，单份输入上限 {} 字节）",
            path.display(),
            meta.len(),
            MAX_SOURCE_BYTES
        ));
    }
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("读不了 {}：{error}", path.display()))?;
    if text.len() as u64 > MAX_SOURCE_BYTES {
        return Err(format!(
            "{} 太大了（超过单份输入上限 {} 字节）",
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
        let dir = tempfile::tempdir().expect("造得出临时目录");
        let small = dir.path().join("small.orionml");
        std::fs::write(&small, "小").expect("写得下");
        assert_eq!(read_text(&small).expect("读得动"), "小");

        let big = dir.path().join("big.orionml");
        let file = std::fs::File::create(&big).expect("建得出");
        file.set_len(MAX_SOURCE_BYTES + 1).expect("撑得大");
        let error = read_text(&big).expect_err("该拒绝");
        assert!(error.contains("big.orionml"), "{error}");
        assert!(error.contains("上限"), "{error}");
    }
}
