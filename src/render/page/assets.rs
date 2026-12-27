use std::path::Path;

use include_dir::{Dir, File, include_dir};

use crate::project::Project;
use crate::support::limits::read_text;

use tracing::warn;

use super::text::escape;

/// The filename of the page template. It is **not** copied into the output by [`copy_assets`] — it is a template, not an asset
pub const TEMPLATE_FILE: &str = "template.html";

/// The filename of the default script
pub const SCRIPT_FILE: &str = "orionml.js";

/// The directory name for assets in the output (pages use paths like `assets/orionml.css`)
pub const ASSET_DIR: &str = "assets";

/// The entire directory embedded at compile time ([`include_dir!`]: reads from disk during compilation, never touches the filesystem at runtime)
static ASSETS: Dir = include_dir!("$CARGO_MANIFEST_DIR/assets");

/// The filename of the body stylesheet. **The body has only this one file**: color variables,
/// general typography, the look of each block, and print rules all live in it — fewer files
/// to distribute, and one less place for a "forgot to bundle a file" silent failure.
pub const CORE_CSS: &str = "orionml.css";

/// The full-page layer **inlined only in `render --full`**: browser reset and the 1080px body column.
///
/// Site mode does not include it — that layer is handled by [`SITE_CSS`]. The page and site
/// shells differ, so forcing them into the same file would either give single-file pages a
/// top bar/cards or add a duplicate reset to the whole site.
pub const PAGE_CSS: &str = "page.css";

/// The part **additional to site mode**: the top bar, the width limit and cards for that column,
/// and the page header/footer.
///
/// Kept separate from the body stylesheet — `render --full` wants a self-contained single-file
/// page, while this is a shell for the whole site and makes no sense for a single-file page.
pub const SITE_CSS: &str = "site.css";

/// The CDN address for mermaid.js (jsDelivr).
pub(super) const MERMAID_CDN: &str = "https://cdn.jsdelivr.net/npm/mermaid@10/dist/mermaid.min.js";

/// The CDN address for KaTeX (jsDelivr).
pub(super) const KATEX_CDN: &str = "https://cdn.jsdelivr.net/npm/katex@0.16.9/dist/katex.min.js";

/// KaTeX's stylesheet. **JS only turns TeX into DOM; fractions, radicals, and spacing rely on
/// this CSS**; with JS alone, formulas appear but are not typeset correctly.
pub(super) const KATEX_CSS_CDN: &str =
    "https://cdn.jsdelivr.net/npm/katex@0.16.9/dist/katex.min.css";

/// The CDN address for highlight.js (jsDelivr).
pub(super) const HLJS_CDN: &str =
    "https://cdn.jsdelivr.net/gh/highlightjs/cdn-release@11.7.0/build/highlight.min.js";

/// The CDN addresses for highlight.js's GitHub themes (light / dark) (jsDelivr).
///
/// The light file has no `-light` in its name — that is the old highlight.js convention:
/// `github` is light, and only the dark one has `-dark`. **Both** are included: the
/// `media="prefers-color-scheme: …"` on the `<link>` lets the current color scheme pick
/// for itself, so switching themes needs no re-render.
pub(super) const HLJS_CSS_LIGHT_CDN: &str =
    "https://cdn.jsdelivr.net/gh/highlightjs/cdn-release@11.7.0/build/styles/github.min.css";
pub(super) const HLJS_CSS_DARK_CDN: &str =
    "https://cdn.jsdelivr.net/gh/highlightjs/cdn-release@11.7.0/build/styles/github-dark.min.css";

/// A site's own page shell, styles, and script.
///
/// Normal builds prefer `template.html` in the project root and the three files in `assets/`;
/// if they cannot be read, the compile-time embedded defaults are used — so older projects
/// do not have to add the files first. `--builtin` takes the embedded values directly without
/// touching anything in the project.
#[derive(Debug, Clone)]
pub struct SiteFiles {
    pub template: String,
    pub core_css: String,
    pub site_css: String,
    pub script: String,
}

impl SiteFiles {
    /// The compile-time embedded set.
    pub fn embedded() -> Self {
        Self {
            template: template().to_string(),
            core_css: default_css(),
            site_css: asset(SITE_CSS).to_string(),
            script: default_js().to_string(),
        }
    }

    /// Normal builds read override files from the site, falling back to the default for each
    /// missing file; when `builtin` is set, all defaults are used.
    pub fn load(project: &Project, builtin: bool) -> Result<Self, String> {
        if builtin {
            return Ok(Self::embedded());
        }
        let mut fallback = Self::embedded();
        if let Some(template) = read_site_file(project, Path::new(TEMPLATE_FILE), "template.html")?
        {
            warn_missing_placeholders(&template);
            fallback.template = template;
        }
        fallback.core_css = read_site_file(
            project,
            &Path::new(ASSET_DIR).join(CORE_CSS),
            "assets/orionml.css",
        )?
        .unwrap_or(fallback.core_css);
        fallback.site_css = read_site_file(
            project,
            &Path::new(ASSET_DIR).join(SITE_CSS),
            "assets/site.css",
        )?
        .unwrap_or(fallback.site_css);
        fallback.script = read_site_file(
            project,
            &Path::new(ASSET_DIR).join(SCRIPT_FILE),
            "assets/orionml.js",
        )?
        .unwrap_or(fallback.script);
        Ok(fallback)
    }
}

/// Warn when a custom template is missing key placeholders, but do not block the build:
/// the template belongs to the site, and the author may truly intend to omit a section.
/// Losing the body is usually not intentional.
fn warn_missing_placeholders(template: &str) {
    let missing: Vec<String> = ["body", "styles", "scripts"]
        .into_iter()
        .filter(|name| !template.contains(&format!("{{{{{name}}}}}")))
        .map(|name| format!("{{{{{name}}}}}"))
        .collect();
    if !missing.is_empty() {
        warn!(
            placeholders = %missing.join(", "),
            "site template template.html is missing placeholders; the corresponding content will not appear in the output (ignore if intentionally omitted)"
        );
    }
}

/// Read it if it exists in the project, otherwise `None`. Boundaries and symlinks are handled by `Project::contained`.
fn read_site_file(project: &Project, path: &Path, what: &str) -> Result<Option<String>, String> {
    let path = project.contained(path, what)?;
    if !path.exists() {
        return Ok(None);
    }
    read_text(&path).map(Some)
}

/// The default body stylesheet: `orionml.css`
pub fn default_css() -> String {
    asset(CORE_CSS).to_string()
}

/// Full-page styles for single-file `--full`: `page.css` reset and 1080px width limit
pub fn default_page_css() -> &'static str {
    asset(PAGE_CSS)
}

/// Site shell styles: `site.css`
#[cfg(test)]
pub fn default_site_css() -> String {
    asset(SITE_CSS).to_string()
}

/// The default script (the contents of `assets/orionml.js`)
pub fn default_js() -> &'static str {
    asset(SCRIPT_FILE)
}

/// Read an embedded file. Panics with its name if missing — that can only mean `include_dir!` was missing at compile time
pub(crate) fn asset(name: &str) -> &'static str {
    ASSETS
        .get_file(name)
        .and_then(File::contents_utf8)
        .unwrap_or_else(|| panic!("assets/{name} was not embedded"))
}

/// For tests: copy the three built-in assets to `<dest>/assets/`.
#[cfg(test)]
pub fn copy_assets(dest: &Path) -> Result<usize, String> {
    copy_assets_with(&SiteFiles::embedded(), dest)
}

/// Write the three styles/scripts actually used by the site into `<dest>/assets/`.
///
/// `template.html` is not copied: it is a template, not an asset the browser requests.
/// `page.css` is not copied either: it is only inlined for `render --full`, while the
/// site's reset and width limit live in `site.css`.
pub fn copy_assets_with(files: &SiteFiles, dest: &Path) -> Result<usize, String> {
    let dir = dest.join(ASSET_DIR);
    std::fs::create_dir_all(&dir)
        .map_err(|error| format!("cannot create {}: {error}", dir.display()))?;

    for (name, content) in [
        (CORE_CSS, files.core_css.as_bytes()),
        (SITE_CSS, files.site_css.as_bytes()),
        (SCRIPT_FILE, files.script.as_bytes()),
    ] {
        let to = dir.join(name);
        std::fs::write(&to, content)
            .map_err(|error| format!("cannot write {}: {error}", to.display()))?;
    }
    Ok(3)
}

/// The raw template text
pub(crate) fn template() -> &'static str {
    asset(TEMPLATE_FILE)
}

/// The name an asset uses in a URL: just its filename, escaped according to **attribute value** rules.
///
/// Escaping is mandatory: the filename goes into `href="…"` / `src="…"`, and a single quote inside it would terminate the attribute
pub(super) fn asset_url_name(name: &str) -> String {
    escape(name)
}

pub(super) fn link_tag(prefix: &str, name: &str) -> String {
    format!(
        "<link rel=\"stylesheet\" href=\"{}/{}\">",
        escape(prefix),
        asset_url_name(name)
    )
}

pub(super) fn script_tag(prefix: &str, name: &str) -> String {
    format!(
        "<script src=\"{}/{}\" data-orionml-version=\"{}\" data-orionml-mode=\"linked\" data-orionml-runtime=\"orionml\"></script>",
        escape(prefix),
        asset_url_name(name),
        orionml::VERSION
    )
}

/// Wrap each of the user-supplied files in its own tag. Closing tags must be handled — their contents are arbitrary.
///
/// `script` carries the generator version and mount mode in addition to `style`: page scripts
/// may come from inline assets, site links, or variant deferred mounting; `data-orionml-*`
/// lets scripts themselves and diagnostic tools tell them apart.
pub(super) fn inline_blocks(extra: &[String], tag: &str) -> Vec<String> {
    let attrs = if tag == "script" {
        format!(
            " data-orionml-version=\"{}\" data-orionml-mode=\"inline\" data-orionml-runtime=\"extra\"",
            orionml::VERSION
        )
    } else {
        String::new()
    };
    extra
        .iter()
        .map(|text| format!("<{tag}{attrs}>\n{}\n</{tag}>", close_tag(text, tag)))
        .collect()
}

/// Join several blocks, dropping empty ones
pub(super) fn join_blocks(head: String, rest: Vec<String>) -> String {
    std::iter::once(head)
        .chain(rest)
        .filter(|block| !block.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Remove any `</tag` that could close the tag early, in any case.
///
/// What gets removed is "the closing tag together with the `>` after it"; the rest stays
/// as-is — if the user wrote `a</script>b`, the output is still `ab`, whereas `<\/script`
/// (merely inserting a backslash) changes the content.
pub(super) fn close_tag(text: &str, tag: &str) -> String {
    let needle = format!("</{tag}");
    // Fold only ASCII case: byte count matches the original, so offsets in `lower` can slice `text` directly.
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut copied = 0usize;
    let mut search = 0usize;
    while let Some(at) = lower[search..].find(&needle) {
        let start = search + at;
        let end = text[start..]
            .find('>')
            .map(|at| start + at + 1)
            .unwrap_or(text.len());
        out.push_str(&text[copied..start]);
        copied = end;
        search = end;
    }
    out.push_str(&text[copied..]);
    out
}

#[cfg(test)]
mod close_tag_tests {
    use super::close_tag;

    #[test]
    fn drops_every_close_tag_including_the_last() {
        assert_eq!(close_tag("a</style>b</style>c", "style"), "abc");
        assert_eq!(close_tag("a</STYLE>b", "style"), "ab");
        assert_eq!(close_tag("a</style", "style"), "a");
        assert_eq!(close_tag("a</script>b</script>", "script"), "ab");
    }

    #[test]
    fn keeps_repeated_tags_apart() {
        assert_eq!(close_tag("</style>x</style>y", "style"), "xy");
    }
}
