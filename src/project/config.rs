//! `oriondocs.toml`: the handful of project settings for "where things live and what the site is called".
//!
//! The fields are **flat** (unlike mkdocs, which splits them into `[project]` / `[build]`
//! tables): a config is only read a handful of times, and extra tables just add indentation.
//!
//! `deny_unknown_fields` is intentional — a typo in a key (`pages_dir` written as `page_dir`)
//! should be reported at **parse** time, while silently falling back to a default leads to
//! hard-to-diagnose symptoms like "the directory is empty".
//!
//! The fields fall into four categories:
//! - **Required**: `site_name`, `pages_dir`, `templates_dir`, `build_dir`, `index`; none may be an empty string;
//! - **Optional**: `site_description`, `lang`, `base_url`, `repo_url`, `favicon`, `logo`, `footer`, `override_dir`;
//!   omitting them or writing an empty string both mean "not provided", and their respective features are off;
//! - **With defaults**: `theme` defaults to `system`, `theme_color` defaults to `#2f6fd0`,
//!   `max_template_depth` defaults to 64, `interwiki` defaults to an empty table;
//! - **No-op**: `extra_css`, `extra_js`, `nav`, `toc`; when omitted they are empty / not generated.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use tracing::debug;

// Only **reads** `oriondocs.toml`, never writes back (`oriondocs init` copies a skeleton directory, it does not serialize a config)
use serde::Deserialize;

/// Config file name
pub const FILE_NAME: &str = "oriondocs.toml";

/// A project configuration. All paths are **relative to the project root** (the directory containing this file).
///
/// Field order matches the layout in `oriondocs.toml` for easy comparison.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Site name, used in `<title>` (`Page name —— Site name`). **Required**, cannot be empty.
    pub site_name: String,

    /// A one-sentence description, used in `<meta name="description">` (and that snippet in search results).
    /// If omitted, it is not provided or displayed.
    pub site_description: Option<String>,

    /// Site language, used in `<html lang>`. If omitted, it is not provided.
    pub lang: Option<String>,

    /// The site's **absolute** address on the web, such as `https://example.github.io/repo/`.
    ///
    /// Providing it emits `<link rel="canonical">`, while **all in-page links remain relative** —
    /// relative addresses let the whole site live under any subpath; `base_url` only answers
    /// the single question "where are you on the web" (the absolute address for search engines and sharing).
    ///
    /// A trailing `/` is added when needed. If omitted, there is no `canonical` — local previews,
    /// or anyone who just wants to run `build` and take a look, need not think about it upfront.
    pub base_url: Option<String>,

    /// The site's repository URL; may be omitted if there is none.
    pub repo_url: Option<String>,

    /// The small icon on the browser tab (favicon). **Relative to the project root**, not to pages/.
    /// If omitted, there is no `<link>` and the browser draws its own icon
    pub favicon: Option<PathBuf>,

    /// The icon in the header bar **next to** the site name. **Relative to the project root** — same path as `favicon`:
    /// read in, copied into the output's `assets/`, and given a relative URL per page depth.
    ///
    /// **It is separate from `favicon`; if omitted, each stands on its own**: the favicon is that
    /// little square on the browser tab (fixed size, seen from afar), while the logo sits next to the
    /// site name and needs to be legible. A common setup is pointing both at the same image
    /// (`logo = favicon = "assets/logo.svg"`), but they need not match.
    ///
    /// If omitted, there is no `` — the header bar simply lacks it, and nothing else changes.
    pub logo: Option<PathBuf>,

    /// The footer line. **If omitted, there is no footer** (same idea as mkdocs' `copyright`).
    pub footer: Option<String>,

    /// Content directory (required): this directory is scanned, and both `.md` and `.orionml` count as pages.
    pub pages_dir: PathBuf,

    /// Templates directory (required): `<dir>/<name>.orionml` is a page, `::name` resolves from here.
    pub templates_dir: PathBuf,

    /// Maximum nesting depth for user templates. Defaults to 64 if omitted; `0` stops all templates at the first level.
    #[serde(default = "default_max_template_depth")]
    pub max_template_depth: usize,

    /// Site output directory (required): `oriondocs build` writes here.
    pub build_dir: PathBuf,

    /// The home page's page key (required): this page is written to the site root's `index.html`,
    /// and other pages refer back to it via `[[key]]`. It must be a page that actually exists in `pages_dir`.
    pub index: String,

    /// **Override layer directory**: after build completes, copy everything in this directory verbatim into the output.
    /// Existing files are overwritten — useful for `CNAME`, a custom `robots.txt`, replacing a page with hand-written HTML……
    /// If omitted, there is no override layer. Relative to the project root.
    pub override_dir: Option<PathBuf>,

    /// Whole-page theme: `light` / `dark` are fixed, `system` **follows the system**.
    /// If not provided, it is `system`.
    #[serde(default = "default_theme")]
    pub theme: String,

    /// The header background's **theme color**, in hex: `theme_color = "#2f6fd0"` (`#rgb` is also accepted).
    ///
    /// The header is **one solid colored area** (the site name row and the navigation below it), and the
    /// text on top of it is computed on the fly from this color (light backgrounds get near-black text,
    /// dark backgrounds get white text), then darkened one step in dark mode — a bright block on a dark page
    /// is a glaring bright band.
    ///
    /// If not provided, it is `#2f6fd0`.
    #[serde(default = "default_theme_color")]
    pub theme_color: String,

    /// Additional CSS, appended after the default styles in the given order.
    #[serde(default)]
    pub extra_css: Vec<PathBuf>,

    /// Additional JS, appended after the default scripts in the given order.
    #[serde(default)]
    pub extra_js: Vec<PathBuf>,

    /// Navigation bar: the row of links below the header, in mkdocs' `nav` style.
    ///
    /// Each entry can be a string (the display text, referring to "the single site-wide page with this name"),
    /// the legacy single-entry table (display text → page key), or a table with `label`/`page`/`children`
    /// (dropdown / multi-level menu). For example:
    ///
    /// ```toml
    /// nav = [
    ///   "Home",
    ///   { label = "Guide", page = "guide/getting-started", children = [
    ///     { label = "Install", page = "guide/install" },
    ///   ] },
    /// ]
    /// ```
    ///
    /// Page keys are paths under `pages/` (without the extension); `index` is the home page.
    /// If omitted, there is no navigation row.
    #[serde(default)]
    pub nav: Vec<NavEntry>,

    /// The table-of-contents page name (key). `oriondocs build` additionally generates a "page list" page —
    /// it lists every page on the site and automatically adds a button at the end of the navigation bar linking to it.
    /// If omitted, it is not generated.
    pub toc: Option<String>,

    /// Cross-site link namespaces (`[interwiki]` table): `[[namespace:NAME]]` resolves to
    /// the configured URL template. If the template contains `$1`, every occurrence is
    /// replaced with `NAME`; otherwise `NAME` is appended to the URL. Namespace matching is
    /// case-insensitive; the reserved namespace `template` is not allowed.
    #[serde(default)]
    pub interwiki: BTreeMap<String, String>,
}

/// An entry in the navigation bar. Three forms:
///
/// - A plain string: `"Home"` — display text is "Home", referring to the **unique** site-wide page with that name
///   (found using the same `[[name]]` rules: key name, or a site-wide unique file name);
/// - A table (optionally with children):
///   ```toml
///   { label = "Guide", page = "guide/getting-started", children = [
///     { label = "Install", page = "guide/install" },
///   ] }
///   ```
///   `page` may be omitted, in which case it is just a dropdown group; `children` may be omitted, in which case it is a normal link.
///   `overview` can override the text of the "Overview" child automatically added to the parent entry;
/// - Legacy single-entry table: `{ "Guide" = "guide/getting-started" }` — display text is "Guide",
///   referring to `pages/guide/getting-started`. Still supported, but new configs should use `label`/`page` above.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum NavEntry {
    /// String: display text = the page's name (site-wide unique)
    SameName(String),
    /// Table with label/page/children: dropdown menus and multi-level menus
    Node(NavNode),
    /// Legacy single-entry table: display text → page key
    Named(BTreeMap<String, String>),
}

/// A structured navigation entry. `label` is required; `page` is the page this entry itself points to;
/// `children` are the dropdown/multi-level sub-entries. When a parent has both `page` and `children`, the renderer
/// automatically adds an "Overview" item at the top of the menu linking to the parent page, so the parent page does not disappear from navigation.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct NavNode {
    /// Display text
    pub label: String,
    /// The site page key this entry points to; omitted means it is just a group
    #[serde(default)]
    pub page: Option<String>,
    /// Text for the automatically added "Overview" child; only meaningful when both page and children are present
    #[serde(default)]
    pub overview: Option<String>,
    /// Dropdown/multi-level sub-entries
    #[serde(default)]
    pub children: Vec<NavEntry>,
}

/// `Default` and serde's `default = …` functions are the **same set** —
/// writing each twice would make "deserializing an empty config" and "`Config::default()`" give different answers,
/// and that discrepancy would only show up in tests.
impl Default for Config {
    fn default() -> Self {
        Config {
            site_name: default_site_name(),
            site_description: None,
            lang: None,
            base_url: None,
            repo_url: None,
            favicon: None,
            logo: None,
            footer: None,
            pages_dir: default_pages_dir(),
            templates_dir: default_templates_dir(),
            max_template_depth: default_max_template_depth(),
            build_dir: default_site_dir(),
            index: default_index(),
            override_dir: None,
            theme: default_theme(),
            theme_color: default_theme_color(),
            extra_css: Vec::new(),
            extra_js: Vec::new(),
            nav: Vec::new(),
            toc: None,
            interwiki: BTreeMap::new(),
        }
    }
}

fn default_site_name() -> String {
    "My Site".to_string()
}

fn default_pages_dir() -> PathBuf {
    PathBuf::from("pages")
}

fn default_templates_dir() -> PathBuf {
    PathBuf::from("templates")
}

fn default_site_dir() -> PathBuf {
    PathBuf::from("build")
}

fn default_index() -> String {
    "index".to_string()
}

fn default_max_template_depth() -> usize {
    64
}

fn default_theme() -> String {
    "system".to_string()
}

fn default_theme_color() -> String {
    "#2f6fd0".to_string()
}

/// The three accepted values for `theme`, the same set as `render --theme`.
/// `system` is not a color scheme; it means "follow the system"
pub const THEMES: [&str; 3] = ["system", "light", "dark"];

impl Config {
    /// Load a config. If it cannot be read or is malformed, say clearly **where** it is wrong
    pub fn load(root: &Path) -> Result<Config, String> {
        let path = root.join(FILE_NAME);
        let meta = std::fs::symlink_metadata(&path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        if meta.file_type().is_symlink() {
            return Err(format!(
                "{} is a symlink; the project config must live in the project directory, not be read from outside",
                path.display()
            ));
        }
        let text = std::fs::read_to_string(&path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        let mut config: Config = toml::from_str(&text)
            .map_err(|error| format!("error in {}:\n{error}", path.display()))?;
        config.normalize();
        config.check()?;
        config.check_paths(root)?;
        debug!(path = %path.display(), site = %config.site_name, "config validated");
        Ok(config)
    }

    /// Normalize "written as an empty string" to "not written": an empty string equals omission.
    ///
    /// For the two fields with defaults (`theme` / `theme_color`), an empty string also falls back to the default.
    fn normalize(&mut self) {
        fn clean(value: &mut Option<String>) {
            if value.as_deref().is_some_and(|text| text.trim().is_empty()) {
                *value = None;
            }
        }
        clean(&mut self.site_description);
        clean(&mut self.lang);
        clean(&mut self.base_url);
        clean(&mut self.repo_url);
        clean(&mut self.footer);
        clean(&mut self.toc);

        fn clean_path(value: &mut Option<PathBuf>) {
            if value
                .as_deref()
                .is_some_and(|path| path.as_os_str().is_empty())
            {
                *value = None;
            }
        }
        clean_path(&mut self.favicon);
        clean_path(&mut self.logo);
        clean_path(&mut self.override_dir);

        if self.theme.trim().is_empty() {
            self.theme = default_theme();
        }
        if self.theme_color.trim().is_empty() {
            self.theme_color = default_theme_color();
        }
    }

    /// Every path in the config must stay inside the project root. `pages_dir` / `templates_dir` /
    /// `build_dir` are project content, as are `favicon` / `logo` / the override layer / extra assets;
    /// absolute paths, `..`, and symlinks could all make the build read outside the project.
    ///
    /// Kept separate from [`Config::check`]: that one only does filesystem-independent format validation,
    /// so tests and the `oriondocs init` skeleton can use it on its own.
    pub fn check_paths(&self, root: &Path) -> Result<(), String> {
        for (what, path) in [
            ("pages_dir", Some(&self.pages_dir)),
            ("templates_dir", Some(&self.templates_dir)),
            ("build_dir", Some(&self.build_dir)),
            ("favicon", self.favicon.as_ref()),
            ("logo", self.logo.as_ref()),
            ("override_dir", self.override_dir.as_ref()),
        ] {
            if let Some(path) = path {
                crate::project::contained(root, path, what)?;
            }
        }
        for (what, paths) in [("extra_css", &self.extra_css), ("extra_js", &self.extra_js)] {
            for (index, path) in paths.iter().enumerate() {
                crate::project::contained(root, path, &format!("{what}[{index}]"))?;
            }
        }
        Ok(())
    }

    /// Catch errors at parse time whenever possible — something like "the theme must be one of those three values"
    /// should not wait until `build` is halfway done to surface.
    pub fn check(&self) -> Result<(), String> {
        // Required fields cannot be empty
        if self.site_name.trim().is_empty() {
            return Err("site_name cannot be empty".to_string());
        }
        if self.pages_dir.as_os_str().is_empty() {
            return Err("pages_dir cannot be empty".to_string());
        }
        if self.templates_dir.as_os_str().is_empty() {
            return Err("templates_dir cannot be empty".to_string());
        }
        if self.build_dir.as_os_str().is_empty() {
            return Err("build_dir cannot be empty".to_string());
        }
        if self.index.trim().is_empty() {
            return Err("index cannot be empty: it is the home page's page key".to_string());
        }
        crate::project::site::check_key(self.index.trim())
            .map_err(|why| format!("index: {why}"))?;
        if self.max_template_depth == 0 {
            return Err("max_template_depth must be at least 1".to_string());
        }

        // For optional fields, an empty string equals omission: handle empty strings as None uniformly
        // when used; here we only do format validation
        if !THEMES.contains(&self.theme.as_str()) {
            return Err(format!(
                "theme must be system, light, or dark, got \"{}\"",
                self.theme
            ));
        }
        // The theme color is used at **build time** to compute the text color and dark-mode variant,
        // so only hex is accepted — names and function syntax can put more into the string than just a color,
        // and this value ends up in `<style>` and `<meta>`.
        // A bad value would show up across the whole site's header, so the error belongs here, not halfway through rendering
        if crate::support::color::Color::parse(&self.theme_color).is_none() {
            return Err(format!(
                "theme_color must be a hex color such as \"#2f6fd0\" (#rgb and #rrggbb are both accepted), \
                 got \"{}\"",
                self.theme_color
            ));
        }
        // Only http/https schemes are accepted — misconfigured, the canonical would be a bad address,
        // and this kind of error is completely invisible in the output (search engines just ignore it)
        if let Some(url) = &self.base_url {
            let trimmed = url.trim();
            if !trimmed.is_empty()
                && !trimmed.starts_with("http://")
                && !trimmed.starts_with("https://")
            {
                return Err(format!(
                    "base_url must start with http:// or https://, got \"{trimmed}\""
                ));
            }
        }
        // Every navigation entry must be understandable: empty text, an empty page, or neither page nor children
        // would all be swallowed by navigation rendering; the error belongs here rather than after the site is missing an item
        check_nav(&self.nav)?;
        check_interwiki(&self.interwiki)?;
        // The table-of-contents key also becomes an output path; report it here, not halfway through build
        if let Some(toc) = self
            .toc
            .as_deref()
            .map(str::trim)
            .filter(|toc| !toc.is_empty())
        {
            crate::project::site::check_key(toc)?;
        }
        Ok(())
    }
}

/// Validate the `[interwiki]` table: each namespace is a non-empty prefix without colons or
/// whitespace (the reserved `template` namespace is rejected), and each URL is an absolute
/// http/https template.
fn check_interwiki(interwiki: &BTreeMap<String, String>) -> Result<(), String> {
    let mut seen: BTreeMap<String, &str> = BTreeMap::new();
    for (namespace, template) in interwiki {
        let trimmed = namespace.trim();
        if trimmed.is_empty() {
            return Err("interwiki namespace cannot be empty".to_string());
        }
        if trimmed != namespace {
            return Err(format!(
                "interwiki namespace cannot have leading or trailing whitespace: {namespace:?}"
            ));
        }
        if trimmed.contains(':')
            || trimmed.chars().any(char::is_whitespace)
            || trimmed.chars().any(char::is_control)
        {
            return Err(format!(
                "interwiki namespace \"{namespace}\" cannot contain colons, whitespace, or control characters"
            ));
        }
        if trimmed.eq_ignore_ascii_case("template") {
            return Err("interwiki cannot use the reserved namespace template".to_string());
        }
        let lower = trimmed.to_lowercase();
        if let Some(previous) = seen.insert(lower, trimmed) {
            return Err(format!(
                "duplicate interwiki namespace (case-insensitive): {previous} and {trimmed}"
            ));
        }
        let url = template.trim();
        if url.is_empty() {
            return Err(format!("interwiki \"{namespace}\" URL cannot be empty"));
        }
        let lower_url = url.to_ascii_lowercase();
        if !lower_url.starts_with("http://") && !lower_url.starts_with("https://") {
            return Err(format!(
                "interwiki \"{namespace}\" URL must start with http:// or https://, got \"{url}\""
            ));
        }
        if url.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
            return Err(format!(
                "interwiki \"{namespace}\" URL cannot contain whitespace or control characters"
            ));
        }
    }
    Ok(())
}

/// Recursively validate `nav`: the legacy form only checks "one entry, neither side empty"; the new form also checks menu structure.
fn check_nav(entries: &[NavEntry]) -> Result<(), String> {
    for entry in entries {
        match entry {
            NavEntry::SameName(label) => {
                if label.trim().is_empty() {
                    return Err(
                        "an entry in nav is empty — write it like `{ \"Home\" = \"index\" }`"
                            .to_string(),
                    );
                }
            }
            NavEntry::Named(map) => {
                if map.len() != 1 {
                    return Err(format!(
                        "a single-entry table in nav must contain exactly one entry (display text → site page key), got {map:?}"
                    ));
                }
                let (label, key) = map
                    .iter()
                    .next()
                    .expect("we just verified there is only one entry above");
                if label.trim().is_empty() || key.trim().is_empty() {
                    return Err(format!(
                        "in nav, either side of {label:?} → {key:?} is empty"
                    ));
                }
            }
            NavEntry::Node(node) => {
                if node.label.trim().is_empty() {
                    return Err("a nav menu item is missing its label".to_string());
                }
                if let Some(page) = &node.page
                    && page.trim().is_empty()
                {
                    return Err(format!("the page of {:?} in nav is empty", node.label));
                }
                if node.page.is_none() && node.children.is_empty() {
                    return Err(format!(
                        "the {:?} in nav has neither page nor children — it points to no page",
                        node.label
                    ));
                }
                if let Some(overview) = &node.overview {
                    if node.page.is_none() || node.children.is_empty() {
                        return Err(format!(
                            "the overview of {:?} in nav can only be used with both page and children",
                            node.label
                        ));
                    }
                    if overview.trim().is_empty() {
                        return Err(format!("the overview of {:?} in nav is empty", node.label));
                    }
                }
                check_nav(&node.children)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::SITE;
    use include_dir::File;

    /// The skeleton's `site-template/oriondocs.toml` must actually load back — it is the config of a freshly initialized project,
    /// and breaking it would only surface after the user runs `oriondocs init`
    #[test]
    fn the_skeleton_config_parses_and_says_what_it_says() {
        let text = SITE
            .get_file(FILE_NAME)
            .and_then(File::contents_utf8)
            .expect("the site template contains oriondocs.toml");
        // The skeleton carries a site-name placeholder (which init replaces), and is itself a valid config
        let filled = text.replace(crate::project::SITE_NAME_TOKEN, "My Site");
        let mut config: Config = toml::from_str(&filled).expect("the skeleton config should parse");
        config.normalize();
        config
            .check()
            .expect("the skeleton itself should be a valid config");

        assert_eq!(config.site_name, "My Site");
        assert_eq!(config.pages_dir, PathBuf::from("pages"));
        assert_eq!(config.templates_dir, PathBuf::from("templates"));
        assert_eq!(config.build_dir, PathBuf::from("build"));
        assert_eq!(config.index, "index");
        assert_eq!(config.max_template_depth, 64);
        assert_eq!(config.theme, "system");
        assert_eq!(config.theme_color, "#2f6fd0");
        // The skeleton explicitly provides these fields
        assert_eq!(config.lang.as_deref(), Some("en"));
        assert_eq!(config.footer.as_deref(), Some("Footer text goes here"));
        assert_eq!(config.toc.as_deref(), Some("All Pages"));
        assert!(config.interwiki.is_empty());
    }

    /// The `[interwiki]` table maps namespaces to http/https URL templates and rejects bad prefixes/URLs
    #[test]
    fn interwiki_table_parses_and_is_validated() {
        let base = "site_name = \"A\"\npages_dir = \"p\"\ntemplates_dir = \"t\"\nbuild_dir = \"b\"\nindex = \"index\"\n";
        let config: Config = toml::from_str(&format!(
            "{base}\n[interwiki]\nwikipedia = \"https://en.wikipedia.org/wiki/$1\"\n"
        ))
        .expect("should parse");
        assert_eq!(
            config.interwiki.get("wikipedia").map(String::as_str),
            Some("https://en.wikipedia.org/wiki/$1")
        );
        config.check().expect("a valid interwiki table should pass");

        for (namespace, url) in [
            ("", "https://example.com/$1"),
            ("template", "https://example.com/$1"),
            ("bad name", "https://example.com/$1"),
            ("a:b", "https://example.com/$1"),
            ("w", "ftp://example.com/$1"),
            ("w", "javascript:alert(1)"),
            ("w", "https://example.com/a b"),
        ] {
            let mut config: Config = toml::from_str(base).expect("should parse");
            config
                .interwiki
                .insert(namespace.to_string(), url.to_string());
            let error = config
                .check()
                .expect_err("a bad interwiki entry should be rejected");
            assert!(error.contains("interwiki"), "{error}");
        }

        let mut config: Config = toml::from_str(base).expect("should parse");
        config
            .interwiki
            .insert("W".to_string(), "https://a/$1".to_string());
        config
            .interwiki
            .insert("w".to_string(), "https://b/$1".to_string());
        let error = config
            .check()
            .expect_err("case-insensitive duplicate should be rejected");
        assert!(error.contains("duplicate"), "{error}");
    }

    /// Template nesting limit defaults to 64; writing 0 is a config error, not "unlimited"
    #[test]
    fn max_template_depth_defaults_to_64_and_refuses_zero() {
        let base = "site_name = \"A\"\npages_dir = \"p\"\ntemplates_dir = \"t\"\nbuild_dir = \"b\"\nindex = \"index\"\n";
        let mut config: Config = toml::from_str(base).expect("should parse");
        config.normalize();
        config
            .check()
            .expect("the default should be a valid config");
        assert_eq!(config.max_template_depth, 64);

        let mut zero: Config = toml::from_str(&format!("{base}max_template_depth = 0\n"))
            .expect("should parse structurally");
        zero.normalize();
        let error = zero.check().expect_err("0 should be rejected");
        assert!(error.contains("max_template_depth"), "{error}");
    }

    /// The home page key is required, and must also be a page key that can land in the output
    #[test]
    fn index_is_required_and_checked() {
        let base =
            "site_name = \"A\"\npages_dir = \"p\"\ntemplates_dir = \"t\"\nbuild_dir = \"b\"\n";
        let error = toml::from_str::<Config>(base).expect_err("missing index should error");
        assert!(error.to_string().contains("index"), "{error}");

        for bad in ["", "../x", "a/../b"] {
            let mut config: Config = toml::from_str(&format!("{base}index = \"{bad}\"\n"))
                .expect("should parse structurally");
            config.normalize();
            let error = config.check().expect_err("a bad index should be rejected");
            assert!(error.contains("index"), "{error}");
        }

        let mut good: Config = toml::from_str(&format!("{base}index = \"guide/home\"\n"))
            .expect("should parse structurally");
        good.normalize();
        good.check().expect("nested key should be accepted");
        assert_eq!(good.index, "guide/home");
    }

    /// An empty file is no longer a valid config: required fields are missing, and that should be reported at parse time
    #[test]
    fn an_empty_file_is_missing_required_fields() {
        let error = toml::from_str::<Config>("")
            .expect_err("an empty file should report missing required fields");
        let message = error.to_string();
        assert!(message.contains("site_name"), "{message}");
    }

    /// A misspelled key must be reported at **parse time** — silently using a default leads to "the directory is empty"
    #[test]
    fn a_misspelled_key_is_refused() {
        let error = toml::from_str::<Config>("page_dir = \"pages\"").expect_err("should error");
        assert!(error.to_string().contains("page_dir"), "{error}");
    }

    /// The five required fields cannot be empty strings — an empty string equals omission, and required fields must be given
    #[test]
    fn required_fields_refuse_empty_strings() {
        for (field, text) in [
            (
                "site_name",
                "site_name = \"\"\npages_dir = \"p\"\ntemplates_dir = \"t\"\nbuild_dir = \"b\"\nindex = \"index\"\n",
            ),
            (
                "pages_dir",
                "site_name = \"A\"\npages_dir = \"\"\ntemplates_dir = \"t\"\nbuild_dir = \"b\"\nindex = \"index\"\n",
            ),
            (
                "templates_dir",
                "site_name = \"A\"\npages_dir = \"p\"\ntemplates_dir = \"\"\nbuild_dir = \"b\"\nindex = \"index\"\n",
            ),
            (
                "build_dir",
                "site_name = \"A\"\npages_dir = \"p\"\ntemplates_dir = \"t\"\nbuild_dir = \"\"\nindex = \"index\"\n",
            ),
            (
                "index",
                "site_name = \"A\"\npages_dir = \"p\"\ntemplates_dir = \"t\"\nbuild_dir = \"b\"\nindex = \"\"\n",
            ),
        ] {
            let mut config: Config = toml::from_str(text).expect("should parse structurally");
            config.normalize();
            let error = config
                .check()
                .expect_err("an empty required field should be rejected");
            assert!(error.contains(field), "{field} was not named: {error}");
        }
    }

    /// Writing an empty string for an optional field equals omission: it becomes None after normalization
    #[test]
    fn empty_optional_strings_become_none() {
        let mut config: Config = toml::from_str(
            "site_name = \"A\"\npages_dir = \"p\"\ntemplates_dir = \"t\"\nbuild_dir = \"b\"\nindex = \"index\"\nsite_description = \"\"\nlang = \"\"\nbase_url = \"\"\nrepo_url = \"\"\nfooter = \"\"\ntoc = \"\"\nfavicon = \"\"\nlogo = \"\"\noverride_dir = \"\"\n",
        )
        .expect("should parse");
        config.normalize();
        assert_eq!(config.site_description, None);
        assert_eq!(config.lang, None);
        assert_eq!(config.base_url, None);
        assert_eq!(config.repo_url, None);
        assert_eq!(config.footer, None);
        assert_eq!(config.toc, None);
        assert_eq!(config.favicon, None);
        assert_eq!(config.logo, None);
        assert_eq!(config.override_dir, None);
    }

    /// The theme only accepts those three values, and a wrong value is reported while **loading the config**; defaults to system when omitted
    #[test]
    fn theme_only_takes_system_light_or_dark() {
        let mut config: Config = toml::from_str(
            "site_name = \"A\"\npages_dir = \"p\"\ntemplates_dir = \"t\"\nbuild_dir = \"b\"\nindex = \"index\"\n",
        )
        .expect("should parse");
        config.normalize();
        assert_eq!(config.theme, "system");

        for theme in ["system", "light", "dark"] {
            config.theme = theme.to_string();
            assert!(config.check().is_ok(), "{theme} should be valid");
        }
        config.theme = "blue".to_string();
        let error = config.check().expect_err("blue should error");
        for value in ["system", "light", "dark"] {
            assert!(error.contains(value), "{error}");
        }
    }

    /// Theme color defaults to #2f6fd0 and only accepts hex
    #[test]
    fn theme_color_defaults_and_only_takes_hex() {
        let mut config: Config = toml::from_str(
            "site_name = \"A\"\npages_dir = \"p\"\ntemplates_dir = \"t\"\nbuild_dir = \"b\"\nindex = \"index\"\n",
        )
        .expect("should parse");
        config.normalize();
        assert_eq!(config.theme_color, "#2f6fd0");

        for good in ["#2f6fd0", "#F0C", " #2f6fd0 "] {
            config.theme_color = good.to_string();
            assert!(config.check().is_ok(), "\"{good}\" should be valid");
        }
        for bad in ["red", "rgb(1,2,3)", "#12345", "#12345678", " onload=\"x"] {
            config.theme_color = bad.to_string();
            let error = config.check().expect_err("\"{bad}\" should error");
            assert!(error.contains("theme_color"), "{error}");
        }
    }

    /// `base_url` only accepts http/https — any other address would be completely invisible in the output
    #[test]
    fn base_url_takes_http_or_https() {
        let mut config: Config = toml::from_str(
            "site_name = \"A\"\npages_dir = \"p\"\ntemplates_dir = \"t\"\nbuild_dir = \"b\"\nindex = \"index\"\n",
        )
        .expect("should parse");
        config.normalize();

        for bad in ["ftp://x/", "/repo/"] {
            config.base_url = Some(bad.to_string());
            assert!(config.check().is_err(), "{bad} should be rejected");
        }
        for good in ["https://x.github.io/repo/", "http://127.0.0.1:8080/"] {
            config.base_url = Some(good.to_string());
            assert!(config.check().is_ok(), "{good} should be accepted");
        }
        // Omitted or an empty string should both pass (an empty string becomes None after normalization)
        config.base_url = None;
        assert!(config.check().is_ok());
    }

    /// Both navigation forms parse; malformed ones (empty text, multi-entry table) should be reported at parse time
    #[test]
    fn nav_accepts_both_shapes_and_refuses_bad_ones() {
        let config: Config = toml::from_str(
            r#"
site_name = "A"
pages_dir = "p"
templates_dir = "t"
build_dir = "b"
index = "index"
nav = ["Home", { "Guide" = "guide/getting-started" }]
"#,
        )
        .expect("should parse");
        assert_eq!(config.nav.len(), 2);
        assert_eq!(config.nav[0], NavEntry::SameName("Home".to_string()));
        assert_eq!(
            config.nav[1],
            NavEntry::Named(BTreeMap::from([(
                "Guide".to_string(),
                "guide/getting-started".to_string()
            )]))
        );

        // A single-entry table with two entries — it parses (it is a table, after all), but check should report it
        let mut config: Config = toml::from_str(
            "site_name = \"A\"\npages_dir = \"p\"\ntemplates_dir = \"t\"\nbuild_dir = \"b\"\nindex = \"index\"\nnav = [{ \"A\" = \"a\", \"B\" = \"b\" }]\n",
        )
        .expect("a table with any number of entries parses");
        config.normalize();
        assert!(
            config.check().is_err(),
            "a multi-entry table should not be accepted"
        );

        // Empty display text is also a config error
        let mut config: Config = toml::from_str(
            "site_name = \"A\"\npages_dir = \"p\"\ntemplates_dir = \"t\"\nbuild_dir = \"b\"\nindex = \"index\"\nnav = [\"   \"]\n",
        )
        .expect("should parse");
        config.normalize();
        assert!(config.check().is_err());
    }

    /// New form: dropdown/multi-level menus; structural errors should be reported during check
    #[test]
    fn nav_accepts_nested_menus_and_checks_their_shape() {
        let config: Config = toml::from_str(
            r#"
site_name = "A"
pages_dir = "p"
templates_dir = "t"
build_dir = "b"
index = "index"
nav = [
  { label = "Home", page = "index" },
  { label = "Guide", page = "guide/getting-started", overview = "Overview", children = [
    { label = "Install", page = "guide/install" },
    { label = "Advanced", children = [
      { label = "Plugin", page = "guide/plugin" },
    ] },
  ] },
]
"#,
        )
        .expect("should parse");
        assert!(config.check().is_ok(), "nested menus should pass");
        assert_eq!(config.nav.len(), 2);
        let NavEntry::Node(guide) = &config.nav[1] else {
            panic!("the second entry should be a menu node");
        };
        assert_eq!(guide.label, "Guide");
        assert_eq!(guide.page.as_deref(), Some("guide/getting-started"));
        assert_eq!(guide.overview.as_deref(), Some("Overview"));
        assert_eq!(guide.children.len(), 2);
        let NavEntry::Node(advanced) = &guide.children[1] else {
            panic!("Advanced should be a submenu node");
        };
        let NavEntry::Node(plugin) = &advanced.children[0] else {
            panic!("Plugin should be a leaf node");
        };
        assert_eq!(plugin.label, "Plugin");

        // Only a label, with neither page nor children: it would not appear anywhere
        let mut bad: Config = toml::from_str(
            "site_name = \"A\"\npages_dir = \"p\"\ntemplates_dir = \"t\"\nbuild_dir = \"b\"\nindex = \"index\"\nnav = [{ label = \"Empty\" }]\n",
        )
        .expect("should parse");
        bad.normalize();
        assert!(bad.check().is_err());

        // overview is only valid when page + children are used together
        let mut bad: Config = toml::from_str(
            "site_name = \"A\"\npages_dir = \"p\"\ntemplates_dir = \"t\"\nbuild_dir = \"b\"\nindex = \"index\"\nnav = [{ label = \"A\", page = \"a\", overview = \"Overview\" }]\n",
        )
        .expect("should parse");
        bad.normalize();
        assert!(bad.check().is_err());

        // An empty page is also an error
        let mut bad: Config = toml::from_str(
            "site_name = \"A\"\npages_dir = \"p\"\ntemplates_dir = \"t\"\nbuild_dir = \"b\"\nindex = \"index\"\nnav = [{ label = \"A\", page = \"   \" }]\n",
        )
        .expect("should parse");
        bad.normalize();
        assert!(bad.check().is_err());
    }

    /// `toc` is not generated when omitted: defaults to None
    #[test]
    fn toc_defaults_to_none() {
        let mut config: Config = toml::from_str(
            "site_name = \"A\"\npages_dir = \"p\"\ntemplates_dir = \"t\"\nbuild_dir = \"b\"\nindex = \"index\"\n",
        )
        .expect("should parse");
        config.normalize();
        assert_eq!(config.toc, None);
        assert!(config.check().is_ok());
    }
}
