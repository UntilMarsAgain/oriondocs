//! Percent encoding/decoding — where an address is written determines the form.
//!
//! | Function | Strategy | Used by, and why |
//! |---|---|---|
//! | [`decode_exact`] | Decode; `None` if the result is not UTF-8 | `assets`: reports need **what the author wrote**, not a string of `�` |
//! | [`encode_href`] | Encode only ASCII that would break the address, **leaving non-ASCII text as-is** | Internal links and resource URLs: must be readable and editable by hand |
//!
//! The library side (`orionml::targets`, link targets) takes the same "encode
//! only what actually gets in the way" approach for spaces in `[](<…>)` — the
//! same choice as [`encode_href`], but that code lives in another package, so
//! each side has its own implementation.

/// Percent decoding, the **faithful** variant: `None` if the decoded bytes are
/// not valid UTF-8.
///
/// Used where we **speak to people** (reporting which file is missing): falling
/// back to the original string the author wrote beats putting a string of `�` in
/// the report.
pub fn decode_exact(value: &str) -> Option<String> {
    String::from_utf8(decode_bytes(value)).ok()
}

/// The decoded bytes
///
/// Unrecognized `%` sequences (`%GG`, a trailing `%`) are **left as-is**: the
/// address comes from someone else, and guessing its meaning is more likely to
/// go wrong than handling it literally.
fn decode_bytes(value: &str) -> Vec<u8> {
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or("");
            if let Ok(byte) = u8::from_str_radix(hex, 16) {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    out
}

/// Percent encoding, the **`href`** variant: encode only characters that would
/// break the address (`#` splits the address, spaces get rewritten by browsers),
/// and **do not touch non-ASCII at all**.
///
/// The reason is readability: browsers and servers accept UTF-8 paths, while
/// percent-encoded non-ASCII text is unreadable and uneditable by hand on a
/// site — addresses must work for machines and remain editable by people.
pub fn encode_href(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for ch in path.chars() {
        let plain = !ch.is_ascii()
            || ch.is_ascii_alphanumeric()
            || matches!(ch, '-' | '.' | '_' | '/' | '~');
        if plain {
            out.push(ch);
        } else {
            let mut buffer = [0u8; 4];
            for byte in ch.encode_utf8(&mut buffer).as_bytes() {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `href` variant: **non-ASCII text stays**, and only the few troublesome
    /// characters are touched — an encoded address is unreadable
    #[test]
    fn encode_href_keeps_non_ascii_and_encodes_the_troublemakers() {
        assert_eq!(encode_href("/café/install"), "/café/install");
        assert_eq!(encode_href("a b"), "a%20b");
        assert_eq!(encode_href("a#b"), "a%23b");
        assert_eq!(encode_href("a%b"), "a%25b");
        // What stays literal and what gets encoded round-trips through decoding
        assert_eq!(
            decode_exact(&encode_href("café/a b")).as_deref(),
            Some("café/a b")
        );
    }

    /// Unrecognized `%` is not guessed: leave it as-is so it fails as-is
    /// downstream
    #[test]
    fn a_percent_that_is_not_a_code_stays_put() {
        assert_eq!(decode_exact("%GG").as_deref(), Some("%GG"));
        assert_eq!(decode_exact("100%").as_deref(), Some("100%"));
        assert_eq!(decode_exact("%FF"), None);
    }
}
