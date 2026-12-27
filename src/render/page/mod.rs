//! The full-page shell: **this binary's** job, not the library's.
//!
//! The library (`orionml`) provides HTML **fragments** and does not care what it looks like
//! outside or what happens on click. So the shell and the things it carries live by default
//! in `oriondocs/assets/`; a site root may override them by placing `template.html` and files
//! with the same names under `assets/`, and `--builtin` forces the built-in versions:
//!
//! | File | What it is |
//! |---|---|
//! | `template.html` | The page **template**: contains `{{placeholder}}`; a site root can place its own copy to override |
//! | `orionml.css` | **Optional base theme**: color variables, general typography, callout boxes, and printing |
//! | `page.css` | The full-page layer **inlined only in `render --full`**: browser reset and the 1080px body column |
//! | `orionml.js` | **Minimal** default behavior: click to switch tabs |
//! | `site.css` | The shell layer **used only on sites**: top bar, column width limit and cards, page header/footer |
//!
//! Component styles are provided by the standard library's own `::css` templates and are
//! collected into `<head>` with the page; `orionml.css` keeps only optional theming and base
//! typography, and omitting it does not lose component styling.
//!
//! **Neither templates nor assets are written in code**: that whole directory is embedded
//! into the binary at **compile time** by [`include_dir!`], so
//!
//! - `render --full` **inlines** styles and scripts, so one file is the whole page and still
//!   works after being copied elsewhere;
//! - `build` **copies** the assets out of the binary into `assets/`, and pages point at them
//!   with `<link>` / `<script src>` — dozens of pages share one copy instead of embedding it
//!   in every page.
//!
//! The license is MIT, same as the library: **take it freely** — copy it and modify it as you wish.
//!
//! ## Placeholders in the template
//!
//! Names wrapped in double curly braces, eleven in total:
//!
//! | Placeholder | What fills it |
//! |---|---|
//! | `{{lang_attr}}` | The `<html lang="…">` segment; empty when no language is provided |
//! | `{{theme_attr}}` | The theme attribute, e.g. ` data-orionml-theme="dark"`; empty when no theme is pinned (`system` or omitted) |
//! | `{{title}}` | The contents of `<title>` |
//! | `{{icons}}` | `<link rel="icon">`; empty when no favicon is configured |
//! | `{{meta}}` | `<meta name="description">` and `<link rel="canonical">`; **whichever is not configured is omitted** |
//! | `{{env}}` | The OrionML environment JSON (`<script id="orionml-env">`), for browser-side runtime code |
//! | `{{styles}}` | Styles: either an inline `<style>` block or a series of `<link>` tags |
//! | `{{scripts}}` | Scripts: either an inline `<script>` block or a series of `<script src>` tags |
//! | `{{bar}}` | The top bar (**including navigation**), **with its tags**; absent when there is neither a site name nor navigation |
//! | `{{toc}}` | The side table of contents, **with its tags**; only in site mode; empty for single-file pages and pages without headings |
//! | `{{foot}}` | The bottom bar, **with its tags**; the entire block is absent when `copyright` is empty |
//! | `{{body}}` | The body (rendered HTML fragment) |
//!
//! That this table matches [`template()`] / [`document`] is pinned by
//! `the_template_still_has_the_placeholders_the_filler_fills` — if the template renames a
//! placeholder while the filler still looks for the old one, that test fails first.
//!
//! `{{styles}}` / `{{scripts}}` also include the user-supplied files from `--css` / `--js` —
//! they are appended **after the defaults**, so "tweaking" does not require rewriting the
//! default file.
//!
//! **Do not write comments in the template**: comments pass through verbatim into every
//! generated page, and if a comment mentions any of these names, they will still be replaced
//! during filling — so documenting "inside the template" is blocked at both ends. Put
//! explanations in this file's module header (the table above), where they are part of the
//! source and never leak into the output.
//!
//! ## Why the template is not simplified
//!
//! "Whether the template should have placeholders" looks like a matter of taste, but it is
//! really a **troubleshooting** question: when the shell is hard-coded, questions like "is
//! title escaping correct" and "what happens if `</script` slips into a script" can only be
//! answered by reading code. With the template sitting right there, the page skeleton is
//! visible.

use crate::support::color::Color;

mod assets;
mod chrome;
mod text;

#[cfg(test)]
mod tests;

#[cfg(test)]
pub(super) use assets::asset;
#[cfg(test)]
pub use assets::copy_assets;
#[cfg(test)]
pub use assets::default_site_css;
use assets::template;
pub use assets::{
    ASSET_DIR, CORE_CSS, SCRIPT_FILE, SITE_CSS, SiteFiles, TEMPLATE_FILE, copy_assets_with,
    default_css, default_js, default_page_css,
};

use assets::{
    HLJS_CDN, HLJS_CSS_DARK_CDN, HLJS_CSS_LIGHT_CDN, KATEX_CDN, KATEX_CSS_CDN, MERMAID_CDN,
    close_tag, inline_blocks, join_blocks, link_tag, script_tag,
};
use chrome::{bar_color_style, bottom_bar, icons, meta, top_bar};
pub use text::escape;
use text::fill;

/// How styles and scripts enter the page
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub enum Assets {
    /// **All inline**: one file is the whole page, still the same when copied, shared, or
    /// dropped into cloud storage. `render --full` takes this path; `orionml.css` and
    /// `page.css` both go into the same `<style>`
    Inline,
    /// **Linked**: the page points to `<prefix>/<filename>`, and [`copy_assets`] copies the
    /// files there. Sites take this path — dozens of pages share one set of assets
    ///
    /// The prefix is computed **relative to this page** (like `../../assets`) — why levels
    /// must be counted and what happens if miscounted (pages appear unstyled and no error is
    /// reported): see [`crate::project::site::assets_href`]
    Linked(String),
}

/// How front-end assets for mermaid / math / code highlighting are loaded.
///
/// `::mermaid` outputs `<pre class="orionml-mermaid">`, `::math` outputs `<div class="orionml-math">`,
/// and code blocks produce `class="language-…"`; they need mermaid.js / katex.js /
/// highlight.js (along with the light and dark GitHub theme stylesheets) included in the
/// page to draw and highlight in the browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExternalScript {
    /// Load `<script src="…">` from a CDN (the default)
    #[default]
    Cdn,
    /// Load no mermaid / math / code-highlight scripts or styles; the caller is responsible
    None,
}

impl Assets {
    /// Which stylesheets the linked path should include
    ///
    /// Only the site path adds [`SITE_CSS`]: there is no "whole site" shell for single-file
    /// pages. [`Assets::Inline`]'s `page.css` is inlined directly by [`document`] and is not
    /// listed here.
    fn css_files(&self) -> Vec<&'static str> {
        match self {
            Assets::Inline => vec![CORE_CSS],
            Assets::Linked(_) => vec![CORE_CSS, SITE_CSS],
        }
    }
}

/// The site's "top bar and bottom bar" fields — **all single-line strings**.
///
/// Deliberately not markdown: changing the layout of the header/footer layer would mean
/// rewriting it, far more hassle than editing one line in the config. Same idea as mkdocs'
/// `site_name` / `site_description` / `copyright` / `repo_url` — one line on the left of the
/// top bar, one on the right, one in the bottom bar; all are things you can say in one sentence.
///
/// `nav` is the row of links below the top bar — already resolved (display text, address
/// relative to this page, whether it is the current page) by `build` after checking the site;
/// `render --full` supplies the default empty value, so single-file pages have no navigation.
#[derive(Debug, Clone, Default)]
pub struct Chrome {
    /// The site name on the left of the top bar. **Empty means no top bar**
    pub name: String,
    /// The address of the icon **next to** the site name (already prefixed with `assets/` and
    /// the filename). `None` / empty string means no `<img>` — the top bar just lacks it,
    /// everything else unchanged
    pub logo: String,
    /// The description line on the top bar. Also goes into `<meta name="description">`
    pub description: String,
    /// The repository link at the right end of the top bar (http/https only)
    pub repo_url: String,
    /// The **raw text** of the bottom bar line. Empty means no bottom bar.
    ///
    /// Mutually exclusive with `copyright_html`: when `copyright_html` is present, this one
    /// does not appear.
    pub copyright: String,
    /// The bottom bar line parsed by orionml as an HTML fragment. When present, the bottom
    /// bar outputs this HTML directly, so `footer` can use orionml syntax such as `::note`,
    /// `[[internal links]]`, `**bold**`, and so on. Absent means no bottom bar.
    pub copyright_html: Option<String>,
    /// The theme color for the top bar background. `None` means **no override** — the default
    /// comes from the `orionml.css` palette, so each page does not need to carry an identical copy
    pub theme_color: Option<Color>,
    /// The navigation bar: the row of links below the top bar
    pub nav: Vec<NavLink>,
}

/// An item in the navigation bar. Without `children` it is a plain link; with `children` it
/// renders as the title of a dropdown/multi-level menu (`href` empty), with children recursing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavLink {
    /// Display text
    pub label: String,
    /// Address relative to **this page** (like `../manual/`); empty for menu titles
    pub href: String,
    /// Whether this item is the current page — only sets `aria-current="page"`, **changes no
    /// styling**
    pub active: bool,
    /// Dropdown/multi-level children; empty means this item is a leaf link
    pub children: Vec<NavLink>,
}

/// This page's absolute address (`<link rel="canonical">`). `None` when `site_url` is not configured
///
/// **All links within the page remain relative** — relative addresses let the whole site live
/// under any subpath; `canonical` only answers the single question "which page is this on the
/// web" (for search engines and sharing).
#[derive(Debug, Clone, Default)]
pub struct Canonical {
    /// The absolute address of the site root, always ending in `/`. `None` when `site_url` is not configured
    pub root: Option<String>,
    /// This page's relative path within the site (`guide/install/`, empty string for the home page)
    pub path: String,
}

impl Canonical {
    /// This page's full address. `None` means `site_url` is not configured, so there is no `<link>`
    pub fn url(&self) -> Option<String> {
        // Empty string counts as not configured — same rule as the top bar fields. Without
        // this layer, "configured but left blank" would produce a canonical pointing to `/`,
        // telling search engines "the whole site has only one page"
        let root = self.root.as_deref()?.trim().trim_end_matches('/');
        if root.is_empty() {
            return None;
        }
        Some(format!("{root}/{}", self.path))
    }
}

/// The pieces that fill a page into the template
#[derive(Debug)]
pub struct Page<'a> {
    /// The contents of `<title>`
    pub title: &'a str,
    /// `<html lang>`. `None` omits this attribute — not provided, not written.
    pub lang: Option<&'a str>,
    /// Theme: `Some("light" | "dark")` sets `data-orionml-theme`, which selects the `::theme`
    /// sections. `Some("system")` and `None` are **the same** — both follow the system — so the
    /// attribute is omitted
    pub theme: Option<&'a str>,
    /// The top bar and bottom bar fields. The `render --full` path supplies the default
    /// (all empty, so neither appears)
    pub chrome: Chrome,
    /// The absolute address for `<link rel="canonical">`. `render --full` supplies the default
    /// (so there is no `<link>`)
    pub canonical: Canonical,
    /// The address of the small tab icon (already prefixed with `assets/` and the filename).
    /// `None` means no `<link>`; the browser draws one itself
    pub favicon: Option<&'a str>,
    /// The body (rendered HTML fragment)
    pub body: &'a str,
    /// The side table of contents HTML (**with its tags**). In site mode, `build` generates it
    /// from the body headings; `render --full` passes an empty string, so single-file pages
    /// have no sidebar
    pub toc: &'a str,
    /// The files from `--css` / `extra_css`, appended **after** the defaults
    pub extra_css: &'a [String],
    /// The files from `--js` / `extra_js`, appended **after** the defaults
    pub extra_js: &'a [String],
    /// How assets enter the page
    pub assets: Assets,
    /// How front-end assets for mermaid / math / code highlighting are loaded
    pub external_script: ExternalScript,
    /// The front-end features actually used by the body; recorded by the library during
    /// rendering so the page shell no longer counts HTML class names
    pub features: orionml::Features,
    /// The JSON of the OrionML environment snapshot (written into `<script id="orionml-env">`)
    pub env_json: &'a str,
}

/// Fill a full page from the compile-time template (the default path for tests and single-file rendering).
#[allow(dead_code)]
pub fn document(page: &Page) -> String {
    document_with_template(page, template())
}

/// Fill a full page from the given site template.
///
/// `template` is the project root's `template.html` (or the built-in version with `--builtin`);
/// `document` is kept for single-file rendering and tests that do not care about site customization.
pub fn document_with_template(page: &Page, template: &str) -> String {
    let styles = match &page.assets {
        // The inline set **does not include** the site shell: single-file pages have no top bar
        // and no such column. `page.css` comes in only on this path, providing the browser
        // reset and the 1080px body column.
        Assets::Inline => {
            let css = format!("{}\n{}", default_css(), default_page_css());
            format!("<style>\n{}\n</style>", close_tag(&css, "style"))
        }
        Assets::Linked(prefix) => page
            .assets
            .css_files()
            .iter()
            .map(|name| link_tag(prefix, name))
            .collect::<Vec<_>>()
            .join("\n"),
    };
    // Whether highlighting needs assets: decided by the rendering features recorded in the
    // library. The JS and its theme styles move together; decide once and use it in both places.
    let highlight_on = page.external_script == ExternalScript::Cdn && page.features.highlight;
    // Same for math: JS typesetting + KaTeX's own stylesheet, both are required.
    let math_on = page.external_script == ExternalScript::Cdn && page.features.math;
    let katex_css = if math_on {
        vec![format!(
            "<link rel=\"stylesheet\" href=\"{KATEX_CSS_CDN}\">"
        )]
    } else {
        Vec::new()
    };
    // The light and dark highlight.js themes. Same position as the theme-color layers: after
    // the default styles and before user-supplied styles — colors in `--css` still have the
    // final say.
    let hljs_themes = if highlight_on {
        vec![
            format!(
                "<link rel=\"stylesheet\" href=\"{}\" media=\"(prefers-color-scheme: light)\">",
                HLJS_CSS_LIGHT_CDN
            ),
            format!(
                "<link rel=\"stylesheet\" href=\"{}\" media=\"(prefers-color-scheme: dark)\">",
                HLJS_CSS_DARK_CDN
            ),
        ]
    } else {
        Vec::new()
    };
    let styles = join_blocks(styles, katex_css);
    let styles = join_blocks(styles, hljs_themes);
    // The theme-color override layers go **after** the default styles and **before**
    // user-supplied styles: they must override the defaults in the `orionml.css` palette,
    // while user `extra_css` still has the final say
    let styles = join_blocks(styles, vec![bar_color_style(page.chrome.theme_color)]);
    let styles = join_blocks(styles, inline_blocks(page.extra_css, "style"));

    let scripts = match &page.assets {
        Assets::Inline => format!(
            "<script data-orionml-version=\"{}\" data-orionml-mode=\"inline\" data-orionml-runtime=\"orionml\">\n{}\n</script>",
            orionml::VERSION,
            close_tag(default_js(), "script")
        ),
        Assets::Linked(prefix) => script_tag(prefix, SCRIPT_FILE),
    };
    // mermaid / math / highlight.js front-end scripts: if the page uses the corresponding
    // feature, the matching JS must be included to render in the browser. Whether there are
    // code blocks was already checked above by `highlight_on` — the JS and the two theme
    // stylesheets move together.
    let mut diagram_scripts = String::new();
    if page.external_script == ExternalScript::Cdn {
        if page.features.mermaid {
            diagram_scripts.push_str(&format!(
                "<script src=\"{}\" data-orionml-version=\"{}\" data-orionml-mode=\"cdn\" data-orionml-runtime=\"mermaid\"></script>\n",
                MERMAID_CDN,
                orionml::VERSION
            ));
        }
        if math_on {
            diagram_scripts.push_str(&format!(
                "<script src=\"{}\" data-orionml-version=\"{}\" data-orionml-mode=\"cdn\" data-orionml-runtime=\"katex\"></script>\n",
                KATEX_CDN,
                orionml::VERSION
            ));
        }
        if highlight_on {
            diagram_scripts.push_str(&format!(
                "<script src=\"{}\" data-orionml-version=\"{}\" data-orionml-mode=\"cdn\" data-orionml-runtime=\"highlight\"></script>\n",
                HLJS_CDN,
                orionml::VERSION
            ));
        }
    }
    let scripts = join_blocks(scripts, vec![diagram_scripts]);
    let scripts = join_blocks(scripts, inline_blocks(page.extra_js, "script"));

    // Accept only `light` / `dark`. `system` and **omitting it** are the same: the attribute is
    // not written, and the `prefers-color-scheme` rule in `orionml.css` takes over, with light
    // and dark following the system immediately.
    //
    // Strings outside the whitelist never touch `<html>` — so there is no "is escaping
    // correct" concern here, and a misconfigured value is not this layer's job to catch
    // (`Config::check` and clap's value_parser report it first)
    let theme_attr = match page.theme {
        Some(theme) if matches!(theme, "light" | "dark") => {
            format!(" data-orionml-theme=\"{theme}\"")
        }
        _ => String::new(),
    };

    // If no language is provided, **do not write** this attribute (same for an empty string) — consistent with "leave it blank to not provide it" in the config
    let lang_attr = match page.lang.map(str::trim).filter(|lang| !lang.is_empty()) {
        Some(lang) => format!(" lang=\"{}\"", escape(lang)),
        None => String::new(),
    };

    // The side table of contents appears only on the site path: single-file pages have no
    // "whole site" layer and thus no place for a sidebar. The criterion is still how assets
    // enter the page, not whether the caller remembered to pass an empty string.
    let toc = match page.assets {
        Assets::Inline => "",
        Assets::Linked(_) => page.toc,
    };

    let env_script = format!(
        "<script id=\"orionml-env\" type=\"application/json\" data-orionml-version=\"{}\" data-orionml-mode=\"inline\" data-orionml-runtime=\"env\">{}</script>",
        orionml::VERSION,
        page.env_json.replace('<', "\\u003c")
    );

    fill(
        template,
        &[
            ("lang_attr", &lang_attr),
            ("theme_attr", &theme_attr),
            ("title", &escape(page.title)),
            ("styles", &styles),
            ("icons", &icons(page.favicon)),
            ("meta", &meta(&page.chrome, &page.canonical)),
            ("env", &env_script),
            ("scripts", &scripts),
            (
                "bar",
                &top_bar(
                    &page.chrome,
                    page.theme == Some("system") && matches!(page.assets, Assets::Linked(_)),
                ),
            ),
            ("toc", toc),
            ("foot", &bottom_bar(&page.chrome)),
            // The body comes last: it is HTML and should not be treated as a template whose placeholders can still be filled
            ("body", page.body),
        ],
    )
}
