//! **Local files referenced in the body text**: find them, copy them into `assets/`, and rewrite their addresses to point there.
//!
//! ## Why the addresses have to change
//!
//! Output is directory-based: `pages/guide/getting-started.orionml` becomes `build/guide/getting-started/index.html`. Meanwhile,
//! `diagram.png` in the body text is written relative to the **source file** level (`pages/guide/diagram.png`); in the output,
//! it refers to `build/guide/getting-started/diagram.png` — one level deeper, because the page itself gains a directory level.
//!
//! So there are only two options: either copy each asset **into the directory of the page that references it** (addresses stay
//! exactly as they are, at the cost of the same image being copied dozens of times), or rewrite the addresses to the **shared `assets/`**
//! (one copy of each asset, at the cost of modifying HTML). We choose the latter here: `assets/` is already where site assets live (styles, scripts,
//! favicon), so one place is enough.
//!
//! ## Only local relative addresses are recognized
//!
//! Addresses with a scheme (`https:`, `data:`), starting with `/` (site-root-absolute), or starting with `#`
//! are left untouched — they are not "a file", or not something this tool should look up.
//!
//! Anything that resolves **outside `pages/`** is not copied: a `../../../etc/passwd` at this point
//! would become a downloadable file in the site, referenced from an article.

use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

use lol_html::{HtmlRewriter, Settings, element};

use crate::support::url;

/// Result of scanning a page
#[derive(Debug, Default)]
pub struct Scan {
    /// HTML with rewritten addresses
    pub html: String,
    /// One entry per reference; the same target is deduplicated when copying
    pub wanted: Vec<Wanted>,
    /// Referenced but not found under `pages/`
    pub missing: Vec<String>,
}

/// An asset to be copied
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    /// Full path of the source file
    pub from: PathBuf,
    /// Destination in the output (`build/assets/…`)
    pub to: PathBuf,
}

/// Context for a page: addresses are relative to the **source file** level, while output lives elsewhere
#[derive(Debug, Clone)]
pub struct Context<'a> {
    /// **Directory** of this page's source file
    pub page_dir: &'a Path,
    /// Content directory (assets may not escape it)
    pub pages_dir: &'a Path,
    /// Full path of `assets/` in the output
    pub assets_dir: &'a Path,
    /// **Relative** prefix to `assets/` in the page (like `../assets`, computed from page depth)
    pub assets_prefix: &'a str,
}

/// Scan addresses in the body text: rewrite local relative ones to `assets/`, leaving everything else as is.
///
/// Only recognizes **attributes in tags**. A `src="image.png"` appearing in text, comments, or `<script>`/`<style>` content
/// is a literal, not an attribute, and must not be rewritten. Rewriting is handled by `lol_html`:
/// it performs a streaming parse pass and passes through unmodified bytes unchanged.
pub fn scan(html: &str, context: &Context) -> Result<Scan, String> {
    let owned = OwnedContext::new(context);
    let wanted = Arc::new(Mutex::new(Vec::new()));
    let missing = Arc::new(Mutex::new(Vec::new()));
    let wanted_in = Arc::clone(&wanted);
    let missing_in = Arc::clone(&missing);

    let settings = Settings::new().append_element_content_handler(element!("*", move |el| {
        let context = owned.context();
        let mut wanted = wanted_in
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut missing = missing_in
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut changes = Vec::new();
        for attribute in el.attributes() {
            let name = attribute.name();
            if !is_asset_attr(&name) {
                continue;
            }
            let value = attribute.value();
            if let Some(replacement) = resolve_asset(&value, &context, &mut wanted, &mut missing) {
                changes.push((name, replacement));
            }
        }
        drop(wanted);
        drop(missing);
        for (name, value) in changes {
            el.set_attribute(&name, &value).map_err(|error| {
                Box::new(error) as Box<dyn std::error::Error + Send + Sync + 'static>
            })?;
        }
        Ok(())
    }));

    let mut output = Vec::with_capacity(html.len());
    let mut rewriter = HtmlRewriter::new(settings, |chunk: &[u8]| output.extend_from_slice(chunk));
    rewriter
        .write(html.as_bytes())
        .map_err(|error| format!("asset scan failed: {error}"))?;
    rewriter
        .end()
        .map_err(|error| format!("asset scan failed: {error}"))?;
    let html = String::from_utf8(output)
        .map_err(|error| format!("asset scan result is not UTF-8: {error}"))?;

    let wanted = Arc::try_unwrap(wanted)
        .map_err(|_| "asset scan internal state was not released".to_string())?
        .into_inner()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let missing = Arc::try_unwrap(missing)
        .map_err(|_| "asset scan internal state was not released".to_string())?
        .into_inner()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    Ok(Scan {
        html,
        wanted,
        missing,
    })
}

/// The handler requires `'static`, so copy the borrowed context into an owned copy here
struct OwnedContext {
    page_dir: PathBuf,
    pages_dir: PathBuf,
    assets_dir: PathBuf,
    assets_prefix: String,
}

impl OwnedContext {
    fn new(context: &Context) -> Self {
        Self {
            page_dir: context.page_dir.to_path_buf(),
            pages_dir: context.pages_dir.to_path_buf(),
            assets_dir: context.assets_dir.to_path_buf(),
            assets_prefix: context.assets_prefix.to_string(),
        }
    }

    fn context(&self) -> Context<'_> {
        Context {
            page_dir: &self.page_dir,
            pages_dir: &self.pages_dir,
            assets_dir: &self.assets_dir,
            assets_prefix: &self.assets_prefix,
        }
    }
}

fn resolve_asset(
    value: &str,
    context: &Context,
    wanted: &mut Vec<Wanted>,
    missing: &mut Vec<String>,
) -> Option<String> {
    match resolve(value, context) {
        Ok((from, to)) => {
            let relative = to
                .strip_prefix(context.assets_dir)
                .expect("target is inside assets")
                .to_string_lossy()
                .replace('\\', "/");
            wanted.push(Wanted { from, to });
            Some(format!(
                "{}/{}",
                context.assets_prefix,
                url::encode_href(&relative)
            ))
        }
        Err(Skip::NotOurs(reason)) => {
            tracing::debug!(value, reason, "this address is not ours");
            None
        }
        Err(Skip::Missing(value)) => {
            missing.push(value);
            None
        }
    }
}

fn is_asset_attr(name: &str) -> bool {
    name.eq_ignore_ascii_case("src")
        || name.eq_ignore_ascii_case("href")
        || name.eq_ignore_ascii_case("poster")
}

/// Why a local address was not copied — the former is not reported, the latter is
enum Skip {
    /// Not something this tool handles: has a scheme, root-absolute, anchor, or another page
    NotOurs(&'static str),
    /// Looks like it points to a file, but none exists there — this is what should be reported to the author
    Missing(String),
}

/// A local relative address resolves to: where the source file is and where it belongs in the output
fn resolve(value: &str, context: &Context) -> Result<(PathBuf, PathBuf), Skip> {
    // Already an asset address in the output (`assets/orionml-…` or `../assets/orionml-…`) —
    // those are links generated by `::css` / `::js` site mode themselves; no need to look under `pages/`
    let prefix = context.assets_prefix.trim_start_matches("./");
    if value.starts_with(&format!("{prefix}/orionml-")) {
        return Err(Skip::NotOurs("already an asset in the output"));
    }
    // Values ending in `/` are **site-internal addresses** (every one emitted by this page's resolver ends with `/`),
    // not files — do not look for a directory under `pages/another-page/`
    if value.trim().is_empty()
        || value.starts_with('/')
        || value.ends_with('/')
        || value.starts_with('#')
        || value.starts_with('?')
        || has_scheme(value)
    {
        return Err(Skip::NotOurs("not a local relative address"));
    }
    // Incoming addresses may **already be escaped**: markdown-it turns non-ASCII in `href` / `src` into
    // `%E6…`, `targets::encode_target_spaces` pads spaces in link targets with %20, and `&` in
    // `::image src=` is escaped too. Checking whether the file exists uses the **decoded** form — an escaped
    // string will never match a file; if it cannot be decoded as UTF-8, fall back to the string the author wrote, which is what the report should show
    let decoded = url::decode_exact(value).unwrap_or_else(|| value.to_string());
    let source = normalize(&context.page_dir.join(&decoded));
    let Ok(relative) = source.strip_prefix(context.pages_dir) else {
        return Err(Skip::NotOurs("escaped the content directory"));
    };
    if relative.as_os_str().is_empty() || relative.starts_with("..") {
        return Err(Skip::NotOurs("escaped the content directory"));
    }
    // A page counts as itself: a reference to its own page is not an asset
    let is_page = source
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| crate::project::site::PAGE_SUFFIXES.contains(&ext));
    if is_page {
        return Err(Skip::NotOurs("that is another page"));
    }
    // Do not copy symlinks: where a link points is the link's own business, and asset scanning should only collect
    // real files under `pages/`. Following them could bring things from outside into the output.
    // Checking only the final component is not enough: with `pages/link -> /outside`, the final component of `link/secret.png`
    // is a regular file, while the actual escape happens at an intermediate component.
    if has_symlink_component(context.pages_dir, relative) {
        return Err(Skip::Missing(format!(
            "{decoded} (path contains a symlink, not copied)"
        )));
    }
    let Ok(source_real) = source.canonicalize() else {
        return Err(Skip::Missing(decoded.clone()));
    };
    let Ok(pages_real) = context.pages_dir.canonicalize() else {
        return Err(Skip::Missing(decoded.clone()));
    };
    if !source_real.starts_with(&pages_real) {
        return Err(Skip::Missing(format!(
            "{decoded} (path escaped the content directory, not copied)"
        )));
    }
    match std::fs::symlink_metadata(&source) {
        Ok(meta) if meta.is_file() => {}
        _ => return Err(Skip::Missing(decoded.clone())),
    }
    let target = context.assets_dir.join(relative);
    Ok((source, target))
}

/// Neither `root` nor any component from `root` to `relative` may be a symlink.
fn has_symlink_component(root: &Path, relative: &Path) -> bool {
    let mut current = root.to_path_buf();
    if matches!(
        std::fs::symlink_metadata(&current),
        Ok(meta) if meta.file_type().is_symlink()
    ) {
        return true;
    }
    for part in relative.components() {
        current.push(part.as_os_str());
        if matches!(
            std::fs::symlink_metadata(&current),
            Ok(meta) if meta.file_type().is_symlink()
        ) {
            return true;
        }
    }
    false
}

/// Does `foo.png` contain `:` — if so, treat it as a scheme (`https:`, `data:`), not a filename
fn has_scheme(value: &str) -> bool {
    match value.find(':') {
        Some(at) => !value[..at].contains('/'),
        None => false,
    }
}

/// `a/./b/../c` → `a/c`. Purely lexical; does not touch the filesystem (those paths mostly do not exist yet)
fn normalize(path: &Path) -> PathBuf {
    let mut out: Vec<std::ffi::OsString> = Vec::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str().to_os_string()),
        }
    }
    out.iter().collect()
}

/// Actually copy the files to be copied (skip a target that has already been copied).
///
/// **Do not overwrite an existing file with the same name in the output directory**: it holds `orionml.js`, `orionml.css`,
/// `site.css`, and the favicon/logo — things loaded on every page of the site. Silently replacing one of them with a page asset
/// would let an author inject a script into the whole site; report an error on a name collision and let the author rename it.
pub fn copy(wanted: &[Wanted], already: &mut Vec<PathBuf>) -> std::io::Result<usize> {
    let mut copied = 0usize;
    for one in wanted {
        if already.contains(&one.to) {
            continue;
        }
        if one.to.exists() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                format!(
                    "asset has the same name as a built-in site file; refusing to overwrite: {}",
                    one.to.display()
                ),
            ));
        }
        if let Some(parent) = one.to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(&one.from, &one.to)?;
        already.push(one.to.clone());
        copied += 1;
    }
    Ok(copied)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan_ok(html: &str, context: &Context) -> Scan {
        scan(html, context).expect("scan succeeds")
    }

    /// Perspective of a "nested page": `guide/` under the content directory, with prefix `../assets`
    fn context<'a>(page_dir: &'a Path, pages_dir: &'a Path, assets_dir: &'a Path) -> Context<'a> {
        Context {
            page_dir,
            pages_dir,
            assets_dir,
            assets_prefix: "../assets",
        }
    }

    /// Two images referenced on the same page land in two places: same-directory ones follow the directory, parent ones land at the `assets/` root
    #[test]
    fn a_local_image_moves_to_assets_and_its_address_follows() {
        let dir = tempfile::tempdir().expect("creates a temporary directory");
        let pages = dir.path().join("pages");
        let assets = dir.path().join("build/assets");
        std::fs::create_dir_all(pages.join("guide")).expect("creates directories");
        std::fs::write(pages.join("guide/image.png"), "image").expect("writes files");
        std::fs::write(pages.join("other.png"), "another").expect("writes files");

        let html = r#"<p><img src="image.png"> and <img src="../other.png"></p>"#;
        let scan = scan_ok(html, &context(&pages.join("guide"), &pages, &assets));

        assert_eq!(
            scan.html,
            r#"<p><img src="../assets/guide/image.png"> and <img src="../assets/other.png"></p>"#,
            "{}",
            scan.html
        );
        assert_eq!(scan.missing, Vec::<String>::new());
        assert_eq!(
            scan.wanted,
            vec![
                Wanted {
                    from: pages.join("guide/image.png"),
                    to: assets.join("guide/image.png"),
                },
                Wanted {
                    from: pages.join("other.png"),
                    to: assets.join("other.png"),
                },
            ]
        );
    }

    /// A built-in site file already occupies this location: refuse to overwrite instead of silently replacing it
    #[test]
    fn refuses_to_overwrite_a_site_asset() {
        let dir = tempfile::tempdir().expect("creates a temporary directory");
        let pages = dir.path().join("pages");
        let assets = dir.path().join("assets");
        std::fs::create_dir_all(&pages).expect("creates directories");
        std::fs::create_dir_all(&assets).expect("creates directories");
        std::fs::write(pages.join("orionml.js"), "window.__PWNED__ = 1;").expect("writes files");
        std::fs::write(assets.join("orionml.js"), "/* site script */").expect("writes files");

        let scan = scan_ok(
            r#"<img src="orionml.js">"#,
            &context(&pages, &pages, &assets),
        );
        let mut already = Vec::new();
        let error = copy(&scan.wanted, &mut already).expect_err("should refuse");
        assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
        assert!(
            error.to_string().contains("refusing to overwrite"),
            "{error}"
        );
        assert_eq!(
            std::fs::read_to_string(assets.join("orionml.js")).expect("reads files"),
            "/* site script */"
        );
    }

    /// An asset referenced twice is only recorded once for copying
    #[test]
    fn the_same_file_referenced_twice_is_copied_once() {
        let dir = tempfile::tempdir().expect("creates a temporary directory");
        let pages = dir.path().join("pages");
        let assets = dir.path().join("assets");
        std::fs::create_dir_all(&pages).expect("creates directories");
        std::fs::write(pages.join("image.png"), "image").expect("writes files");

        let scan = scan_ok(
            r#"<img src="image.png"><img src="./image.png">"#,
            &context(&pages, &pages, &assets),
        );
        assert_eq!(
            scan.html,
            r#"<img src="../assets/image.png"><img src="../assets/image.png">"#
        );
        assert_eq!(
            scan.wanted.len(),
            2,
            "both references must have their address rewritten"
        );
        let mut already = Vec::new();
        let copied = copy(&scan.wanted, &mut already).expect("copy succeeds");
        assert_eq!(copied, 1, "the same target is copied only once");
    }

    /// Schemes, root-absolute, anchors, cross-page — all left as is
    #[test]
    fn what_is_not_a_local_file_is_left_alone() {
        let dir = tempfile::tempdir().expect("creates a temporary directory");
        let pages = dir.path().join("pages");
        let assets = dir.path().join("assets");
        std::fs::create_dir_all(&pages).expect("creates directories");

        let html = concat!(
            r#"<a href="https://example.com/a.png">external site</a>"#,
            r#"<img src="data:image/png;base64,AAA">"#,
            r##"<img src="/absolute/address.png">"##,
            r##"<a href="#section">anchor</a>"##,
            r#"<a class="orionml-wikilink" href="another-page/">internal</a>"#,
        );
        let scan = scan_ok(html, &context(&pages, &pages, &assets));
        assert_eq!(
            scan.html, html,
            "something that should not change was changed"
        );
        assert!(scan.wanted.is_empty(), "{:?}", scan.wanted);
        assert!(scan.missing.is_empty(), "{:?}", scan.missing);
    }

    /// Do not copy symlinks: where a link points is the link's own business; asset scanning only collects real files
    #[cfg(unix)]
    #[test]
    fn a_symlinked_asset_is_not_copied() {
        let dir = tempfile::tempdir().expect("creates a temporary directory");
        let pages = dir.path().join("pages");
        let assets = dir.path().join("assets");
        let outside = dir.path().join("outside");
        std::fs::create_dir_all(&pages).expect("creates directories");
        std::fs::create_dir_all(&outside).expect("creates directories");
        std::fs::write(outside.join("secret.png"), "must not be copied").expect("writes files");
        std::os::unix::fs::symlink(outside.join("secret.png"), pages.join("image.png"))
            .expect("creates symlink");

        let scan = scan_ok(
            r#"<img src="image.png">"#,
            &context(&pages, &pages, &assets),
        );
        assert!(scan.wanted.is_empty(), "{:?}", scan.wanted);
        assert!(
            scan.missing.iter().any(|one| one.contains("symlink")),
            "{:?}",
            scan.missing
        );
    }

    /// Referenced but missing — the report should include it so the author can spot a typo
    #[test]
    fn a_reference_to_nothing_is_reported() {
        let dir = tempfile::tempdir().expect("creates a temporary directory");
        let pages = dir.path().join("pages");
        let assets = dir.path().join("assets");
        std::fs::create_dir_all(&pages).expect("creates directories");

        let scan = scan_ok(
            r#"<img src="missing-image.png">"#,
            &context(&pages, &pages, &assets),
        );
        assert_eq!(
            scan.html, r#"<img src="missing-image.png">"#,
            "left as is when not found"
        );
        assert_eq!(scan.missing, vec!["missing-image.png".to_string()]);
        assert!(scan.wanted.is_empty());
    }

    /// References escaping `pages/` are not copied — that is a `../../../etc/passwd`
    #[test]
    fn a_reference_climbing_out_of_pages_is_refused() {
        let dir = tempfile::tempdir().expect("creates a temporary directory");
        let pages = dir.path().join("project/pages");
        let assets = dir.path().join("assets");
        std::fs::create_dir_all(&pages).expect("creates directories");
        let secret = dir.path().join("project/passwd.txt");
        std::fs::write(&secret, "must not be copied").expect("writes files");

        let scan = scan_ok(
            r#"<img src="../../passwd.txt">"#,
            &context(&pages, &pages, &assets),
        );
        assert!(
            scan.wanted.is_empty(),
            "copied even though it escaped: {:?}",
            scan.wanted
        );
        // Leave as is, but **do not report missing** — that is not a typo, the author just wrote the wrong place
        assert!(scan.missing.is_empty(), "{:?}", scan.missing);
        assert_eq!(scan.html, r#"<img src="../../passwd.txt">"#);
    }

    /// A reference to another page file is not an asset — use `[[…]]` between pages
    #[test]
    fn a_reference_to_another_page_is_not_an_asset() {
        let dir = tempfile::tempdir().expect("creates a temporary directory");
        let pages = dir.path().join("pages");
        let assets = dir.path().join("assets");
        std::fs::create_dir_all(&pages).expect("creates directories");
        std::fs::write(pages.join("second.orionml"), "# second").expect("writes files");

        let scan = scan_ok(
            r#"<a href="second.orionml">second</a>"#,
            &context(&pages, &pages, &assets),
        );
        assert!(scan.wanted.is_empty(), "{:?}", scan.wanted);
    }

    /// Non-asset attributes (`class=`, `style=`, `<a href=>`, and the like) are never touched
    #[test]
    fn only_those_three_attributes_are_looked_at() {
        let dir = tempfile::tempdir().expect("creates a temporary directory");
        let pages = dir.path().join("pages");
        let assets = dir.path().join("assets");
        std::fs::create_dir_all(&pages).expect("creates directories");
        std::fs::write(pages.join("image.png"), "image").expect("writes files");

        let html = r#"<div class="image.png" data-x="image.png"><img alt="image.png" src="image.png"></div>"#;
        let scan = scan_ok(html, &context(&pages, &pages, &assets));
        assert_eq!(
            scan.html,
            r#"<div class="image.png" data-x="image.png"><img alt="image.png" src="../assets/image.png"></div>"#
        );
        assert_eq!(scan.wanted.len(), 1);
    }

    /// `src=` in text, comments, or `data-src` is not an attribute and must not be rewritten
    #[test]
    fn text_and_comments_that_look_like_attributes_are_left_alone() {
        let dir = tempfile::tempdir().expect("creates a temporary directory");
        let pages = dir.path().join("pages");
        let assets = dir.path().join("assets");
        std::fs::create_dir_all(&pages).expect("creates directories");
        std::fs::write(pages.join("image.png"), "image").expect("writes files");

        let html = concat!(
            r#"<div>body text says src="image.png" like this</div>"#,
            r#"<!-- <img src="image.png"> -->"#,
            r#"<p data-src="image.png">do not touch</p>"#,
        );
        let scan = scan_ok(html, &context(&pages, &pages, &assets));
        assert_eq!(
            scan.html, html,
            "something that should not change was changed"
        );
        assert!(scan.wanted.is_empty(), "{:?}", scan.wanted);
        assert!(scan.missing.is_empty(), "{:?}", scan.missing);
    }

    /// Directory symlinks must be blocked too: checking only the final component misses `link/secret.png`
    #[cfg(unix)]
    #[test]
    fn a_symlinked_directory_on_the_way_is_not_followed() {
        let dir = tempfile::tempdir().expect("creates a temporary directory");
        let pages = dir.path().join("pages");
        let assets = dir.path().join("assets");
        let outside = dir.path().join("outside");
        std::fs::create_dir_all(&pages).expect("creates directories");
        std::fs::create_dir_all(&outside).expect("creates directories");
        std::fs::write(outside.join("secret.png"), "must not be copied").expect("writes files");
        std::os::unix::fs::symlink(&outside, pages.join("link")).expect("creates symlink");

        let html = r#"<img src="link/secret.png">"#;
        let scan = scan_ok(html, &context(&pages, &pages, &assets));
        assert!(scan.wanted.is_empty(), "{:?}", scan.wanted);
        assert_eq!(scan.html, html, "address must not change");
        assert!(
            scan.missing.iter().any(|one| one.contains("symlink")),
            "{:?}",
            scan.missing
        );
    }

    /// Lexical normalization: `a/./b/../c` → `a/c`, and `..` never escapes the root
    #[test]
    fn paths_are_normalized_without_touching_the_disk() {
        assert_eq!(normalize(Path::new("a/./b/../c")), PathBuf::from("a/c"));
        assert_eq!(normalize(Path::new("a/b/../../..")), PathBuf::from(""));
        assert_eq!(
            normalize(Path::new("/alpha/beta/../gamma.orionml")),
            PathBuf::from("/alpha/gamma.orionml")
        );
    }

    /// Path-like values that carry a colon (`C:/x`, `.git`-style) are not treated as schemes, nor copied
    #[test]
    fn schemes_are_spotted() {
        for value in [
            "https://x/y.png",
            "data:image/png;base64,AA",
            "javascript:alert(1)",
        ] {
            assert!(has_scheme(value), "{value} should be treated as a scheme");
        }
        for value in ["a/b:c.png", "./image.png", "../image.png", "image.png"] {
            assert!(
                !has_scheme(value),
                "{value} should not be treated as a scheme"
            );
        }
    }

    /// `src=` / `href=` inside `<script>` / `<style>` **content** are script/style literals,
    /// not HTML attributes to rewrite — `document.write('<img src="image.png">')` in `::js`
    /// is a string in a program; changing it changes semantics, and the copied file would still point to the wrong place
    #[test]
    fn script_and_style_content_is_left_alone() {
        let dir = tempfile::tempdir().expect("creates a temporary directory");
        let pages = dir.path().join("pages");
        let assets = dir.path().join("assets");
        std::fs::create_dir_all(&pages).expect("creates directories");
        std::fs::write(pages.join("image.png"), "image").expect("writes files");

        // None of the `src="image.png"` occurrences inside script strings are touched — even if the file really exists under pages/
        let html = concat!(
            r#"<script>document.write('<img src="image.png">')</script>"#,
            r#"<img src="image.png">"#,
        );
        let scan = scan_ok(html, &context(&pages, &pages, &assets));
        assert_eq!(
            scan.html,
            concat!(
                r#"<script>document.write('<img src="image.png">')</script>"#,
                r#"<img src="../assets/image.png">"#,
            ),
            "{}",
            scan.html
        );
        // Only the one `img` reference outside the script was copied
        assert_eq!(scan.wanted.len(), 1, "{:?}", scan.wanted);
        // The one inside the script is not counted as a missing asset
        assert!(scan.missing.is_empty(), "{:?}", scan.missing);
    }

    /// `url("image.png")` inside `<style>` is likewise untouched — it is a literal in style content
    #[test]
    fn style_content_urls_are_left_alone() {
        let dir = tempfile::tempdir().expect("creates a temporary directory");
        let pages = dir.path().join("pages");
        let assets = dir.path().join("assets");
        std::fs::create_dir_all(&pages).expect("creates directories");
        std::fs::write(pages.join("image.png"), "image").expect("writes files");

        let html = r#"<style>.a { background: url("image.png") }</style>"#;
        let scan = scan_ok(html, &context(&pages, &pages, &assets));
        assert_eq!(scan.html, html, "addresses in styles must not change");
        assert!(scan.wanted.is_empty(), "{:?}", scan.wanted);
        assert!(scan.missing.is_empty(), "{:?}", scan.missing);
    }

    /// `<template data-orionml-asset=…>` is a placeholder for deferred assets; the whole block must be preserved as is
    #[test]
    fn a_deferred_asset_placeholder_is_preserved() {
        let dir = tempfile::tempdir().expect("creates a temporary directory");
        let pages = dir.path().join("pages");
        let assets = dir.path().join("assets");
        std::fs::create_dir_all(&pages).expect("creates directories");
        std::fs::write(pages.join("image.png"), "image").expect("writes files");

        let html = concat!(
            r#"<template data-orionml-asset="css" data-orionml-key="g:v:css:0123">.a{color:red}</template>"#,
            r#"<img src="image.png">"#,
        );
        let scan = scan_ok(html, &context(&pages, &pages, &assets));
        assert_eq!(
            scan.html,
            concat!(
                r#"<template data-orionml-asset="css" data-orionml-key="g:v:css:0123">.a{color:red}</template>"#,
                r#"<img src="../assets/image.png">"#,
            ),
            "{}",
            scan.html
        );
    }

    /// Unquoted attribute values can also be parsed; after rewriting they are normalized to quoted form
    #[test]
    fn an_unquoted_attribute_is_rewritten() {
        let dir = tempfile::tempdir().expect("creates a temporary directory");
        let pages = dir.path().join("pages");
        let assets = dir.path().join("assets");
        std::fs::create_dir_all(&pages).expect("creates directories");
        std::fs::write(pages.join("image.png"), "image").expect("writes files");

        let scan = scan_ok(r#"<img src=image.png>"#, &context(&pages, &pages, &assets));
        assert_eq!(
            scan.html, r#"<img src="../assets/image.png">"#,
            "{}",
            scan.html
        );
        assert_eq!(scan.wanted.len(), 1, "{:?}", scan.wanted);
    }
}
