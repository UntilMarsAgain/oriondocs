use std::path::PathBuf;

use crate::support::url::encode_href;

use super::PAGE_SUFFIXES;

/// Strip a trailing page suffix (with the dot, case-insensitive — normalization lowercases
/// anyway). Anything that is not `.orionml` is kept as-is: the `.notes` in `2.0.notes` should not be
/// cut off as a suffix
pub(super) fn strip_suffix(text: &str) -> &str {
    PAGE_SUFFIXES
        .iter()
        .find_map(|suffix| {
            let cut = text.len().checked_sub(suffix.len() + 1)?;
            // Compare before slicing: `cut` may not land on a character boundary (the length of
            // `getting-started` can make the `.orionml` attempt slice mid-character), and `text[..cut]` would
            // panic immediately
            let dotted = format!(".{suffix}");
            text.get(cut..)
                .filter(|tail| tail.eq_ignore_ascii_case(&dotted))
                .map(|_| &text[..cut])
        })
        .unwrap_or(text)
}

/// Validation of a page key: the key eventually becomes a path in the output, so no segment may
/// be `.` / `..`, and it may not contain backslashes or control characters. **Call this before
/// computing the output path** — a key that fails validation should never even be assembled into
/// a `PathBuf`.
///
/// A backslash is a legal filename character on Unix, but a separator on Windows; if a key were
/// interpreted differently on the two sides, the same project would produce different output on
/// the two platforms. Reject it uniformly here.
pub fn check_key(key: &str) -> Result<(), String> {
    if key.is_empty() {
        return Err("page key cannot be empty".to_string());
    }
    for segment in key.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(format!(
                "page key \"{key}\" contains a segment that is not a page name (empty segment, `.`, or `..`)"
            ));
        }
        if segment.contains('\\') {
            return Err(format!(
                "page key \"{key}\" must not contain backslashes -- use `/` for directory levels"
            ));
        }
        if segment.chars().any(char::is_control) {
            return Err(format!("page key \"{key}\" contains a control character"));
        }
        // These names cannot be used as file/directory names on Windows. Sites usually need to
        // build cross-platform, so reject them on every platform instead of waiting until it
        // blows up on Windows.
        if windows_reserved(segment) {
            return Err(format!(
                "segment \"{segment}\" in page key \"{key}\" is a Windows reserved name; choose another name"
            ));
        }
    }
    Ok(())
}

/// Windows device names (case-insensitive, with or without an extension)
fn windows_reserved(segment: &str) -> bool {
    let stem = segment
        .split('.')
        .next()
        .unwrap_or(segment)
        .to_ascii_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    let Some(rest) = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
    else {
        return false;
    };
    // COM1..COM9 / LPT1..LPT9; COM0 and COM10 are not reserved names
    rest.len() == 1 && matches!(rest.as_bytes()[0], b'1'..=b'9')
}

/// Output file: `<key>/index.html`.
///
/// **The home page is the exception**: the page that `index` in `oriondocs.toml` points to lands
/// at `build/index.html`, not `<key>/index.html` — the latter would add an unreachable directory
/// level at the site root.
///
/// This blocks `.` / `..` once more: callers should have gone through [`check_key`] first, but
/// path assembly is the last gate and cannot rely on upstream callers remembering to check.
pub fn output_of(key: &str, home: &str) -> PathBuf {
    let mut out = PathBuf::new();
    if key != home {
        for segment in key.split('/') {
            if segment.is_empty() || segment == "." || segment == ".." {
                continue;
            }
            out.push(segment);
        }
    }
    out.push("index.html");
    out
}

/// The **normalized** form of a link target: the key used for table lookups.
///
/// Loose enough to accept what people write by hand, strict enough not to misidentify:
/// `\` treated as `/`, leading/trailing whitespace, leading `./` and `/`, trailing `/`, and the
/// `.orionml` suffix are all stripped; comparison is case-insensitive. An empty string is not a
/// target.
pub fn normalize(target: &str) -> Option<String> {
    let mut text = target.trim().replace('\\', "/");
    text = text.trim_start_matches('/').to_string();
    text = text.strip_prefix("./").unwrap_or(&text).to_string();
    text = strip_suffix(text.trim_end_matches('/')).to_string();
    (!text.is_empty()).then(|| text.to_lowercase())
}

/// A target starting with `template:` is a **template page**, not an in-site page
pub fn is_template_target(target: &str) -> bool {
    let trimmed = target.trim();
    trimmed
        .split_once(':')
        .is_some_and(|(prefix, _)| prefix.trim().eq_ignore_ascii_case("template"))
}

/// Walk from a page to the site-root assets directory: `../` × (number of key segments) + `assets`.
///
/// Like [`href`], this has to count levels: output uses directory-style URLs, so writing
/// `assets/orionml.css` inside `example/` resolves to `/example/assets/orionml.css` — nothing is there,
/// so **all styles and scripts are lost, without any error** (the page still renders, just naked).
pub fn assets_href(key: &str, home: &str) -> String {
    format!(
        "{}{}",
        "../".repeat(segments(key, home)),
        crate::render::page::ASSET_DIR
    )
}

/// The URL from `from` (a page key) to `to`.
///
/// **Pages are relative to each other**, with one `../` per level walked up, and the target
/// always ends in `/` — the output is a **directory**, not a file. Relative URLs rather than
/// absolute ones computed from the site root: this way links still work when `build/index.html`
/// is copied anywhere or mounted under a subpath.
///
/// Number of levels to walk up = **number of segments in `from`**: a page with key
/// `guide/deep/install` lands at `/guide/deep/install/`, so getting from there back to the site root takes
/// three levels. The home page sits at the site root (`build/index.html`, 0 segments), so it
/// walks up 0 levels.
///
/// Home is **not** a special case: `../` × 0 is the empty string, which in a URL means the current
/// directory — which is home itself.
pub fn href(from: &str, to: &str, home: &str) -> String {
    // Home cannot take the path below: it has no `<root>/<key>/` directory, and walking up just
    // returns to itself
    if to == home {
        return root_href(from, home);
    }
    let mut out = "../".repeat(segments(from, home));
    out.push_str(&encode_href(to));
    out.push('/');
    out
}

/// How many segments a key has. The home page sits at the site root, so it **counts as 0
/// segments** — it is not the `<root>/<key>/` directory, but the `<root>/index.html` file
fn segments(key: &str, home: &str) -> usize {
    if key == home {
        return 0;
    }
    key.split('/').filter(|one| !one.is_empty()).count()
}

/// The URL from `from` to the site root: `../` × [`segments`]
///
/// Home returns `./` rather than an empty string: an empty string in a URL means "current
/// directory", and from `/example/` that is `/example/` itself — a home link pointing to itself looks
/// broken
fn root_href(from: &str, home: &str) -> String {
    let depth = segments(from, home);
    if depth == 0 {
        return String::from("./");
    }
    "../".repeat(depth)
}
