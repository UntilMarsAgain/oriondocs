//! Sites: the set of pages scanned from `pages/`, plus in-site addresses for `[[target]]`.
//!
//! This is **the only place where red links are useful**. When rendering a single note, it
//! doesn't matter where `[[getting-started]]` points — on the command line there is no notion of "does that
//! page exist", so a red link is just another way of saying "no prefix configured". In a project,
//! though, `pages/` is the whole truth: writing `[[getting-started]]` on a page **says that the page should
//! exist**, and if it doesn't, that should be pointed out — the author forgot to write a page, not
//! a flaw in the tool.
//!
//! ## How a target resolves to a page
//!
//! Try two forms in order; only if neither matches is it a red link:
//!
//! 1. **Full path**: `pages/guide/getting-started.orionml` written as `[[guide/getting-started]]` (suffix optional,
//!    both `/` and `\` accepted);
//! 2. **Filename**: `[[getting-started]]` — matches when there is exactly one `getting-started` in the site; when there
//!    are **several**, don't guess — treat it as a red link and list all candidates in the report
//!    (guessing the wrong link is much worse than a missing link).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::support::url::encode_href;

use tracing::debug;

mod links;
mod paths;

pub use links::Links;
use paths::strip_suffix;
pub use paths::{assets_href, check_key, href, normalize, output_of};

#[cfg(test)]
mod tests;

/// Page suffix: only `.orionml` is recognized.
pub const PAGE_SUFFIXES: [&str; 1] = ["orionml"];

/// One page in a site
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    /// Source file (full path)
    pub source: PathBuf,
    /// Key: relative to `pages/`, suffix stripped, `/`-separated. `pages/guide/getting-started.orionml` is `guide/getting-started`
    pub key: String,
    /// Output file (relative to `site_dir`). Always `<key>/index.html`
    pub output: PathBuf,
}

impl Page {
    /// Display name: the last segment of the key (`guide/getting-started` → `getting-started`)
    pub fn stem(&self) -> &str {
        self.key.rsplit('/').next().unwrap_or(&self.key)
    }

    /// This page's **URL path** in the site (`guide/getting-started/`, ending in `/`; empty string for home)
    ///
    /// Like [`href`], it is directory-style: the output is `<key>/index.html`, so the URL is
    /// `<key>/`. The home page sits at the site root without its own level, hence the empty string.
    pub fn url_path(&self, home: &str) -> String {
        if self.key == home {
            return String::new();
        }
        format!("{}/", encode_href(&self.key))
    }
}

/// One red link: which **page** had which target, and **why** it didn't resolve to a page
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Missing {
    /// The page where the problem occurred (key)
    pub page: String,
    /// The target exactly as written in the body
    pub target: String,
    /// Not found / ambiguous — the latter must list candidates, or the author is stuck
    pub why: String,
}

/// A site: page table plus lookup tables
#[derive(Debug, Default, Clone)]
pub struct Site {
    /// Home page key (`index` in `oriondocs.toml` resolves to this)
    home: String,
    pages: Vec<Page>,
    /// Normalized key → page index
    by_key: HashMap<String, usize>,
    /// Normalized filename → page indices (one filename may map to several pages)
    by_stem: HashMap<String, Vec<usize>>,
    /// Pages whose keys collided; these must be called out in the report
    duplicates: Vec<String>,
    /// Files under `pages/` that are **not** pages (images and so on). This version does not copy
    /// them into the site, but does report them — silently skipping them would make the author
    /// think the images are in the site too
    others: Vec<String>,
}

impl Site {
    /// Recursively scan `pages_dir`, collecting `.orionml` files.
    ///
    /// The ordering is sorted (first by key, then by suffix) — directory order is
    /// nondeterministic, while the output and "which page wins" must be stable, or two builds of
    /// the same project would differ.
    pub fn collect(pages_dir: &Path, home: &str) -> Result<Site, String> {
        let mut found: Vec<Page> = Vec::new();
        let mut others: Vec<String> = Vec::new();
        walk(pages_dir, pages_dir, &mut found, &mut others)
            .map_err(|error| format!("cannot scan {}: {error}", pages_dir.display()))?;
        others.sort();
        found.sort_by(|left, right| left.key.cmp(&right.key));

        let requested = normalize(home)
            .ok_or_else(|| "index cannot be empty: it is the home page key".to_string())?;
        check_key(&requested)?;

        let mut site = Site {
            others,
            ..Site::default()
        };
        for page in found {
            // The key eventually becomes a path in the output. Validate before computing `output` —
            // with filenames like `a\..\..\x`, the constructed path can escape the site directory.
            check_key(&page.key).map_err(|why| format!("{}: {why}", page.source.display()))?;
            let key = normalize(&page.key).unwrap_or_default();
            let at = site.pages.len();
            if site.by_key.contains_key(&key) {
                site.duplicates.push(page.key.clone());
                continue;
            }
            site.by_key.insert(key.clone(), at);
            let stem = key.rsplit('/').next().unwrap_or(&key).to_string();
            site.by_stem.entry(stem).or_default().push(at);
            site.pages.push(page);
        }

        let home_key = site
            .by_key(&requested)
            .map(|page| page.key.clone())
            .ok_or_else(|| {
                format!("oriondocs.toml's index points to \"{home}\", but the pages directory has no such page")
            })?;
        site.home = home_key.clone();
        for page in &mut site.pages {
            page.output = output_of(&page.key, &site.home);
        }

        debug!(pages = site.pages.len(), home = %site.home, "scanned pages");
        for duplicate in &site.duplicates {
            // warn rather than debug: with two same-named pages the latter is never rendered, and
            // the author needs to know
            tracing::debug!(page = %duplicate, "two pages collided on the same key; only the first one in order was rendered");
        }
        Ok(site)
    }

    /// All pages, in scan order
    pub fn pages(&self) -> &[Page] {
        &self.pages
    }

    /// Home page key (the page `index` in `oriondocs.toml` resolves to)
    pub fn home(&self) -> &str {
        &self.home
    }

    /// In-site relative URL from `from` to `to` (home is determined by `self.home`)
    pub fn href(&self, from: &str, to: &str) -> String {
        href(from, to, &self.home)
    }

    /// Relative prefix from the page `key` back to site assets
    pub fn assets_href(&self, key: &str) -> String {
        assets_href(key, &self.home)
    }

    /// Add a page to the site that was **not scanned from `pages/`** (a TOC page, say).
    ///
    /// Returns an error if the key collides with an existing one (or one added earlier) —
    /// a generated page should not silently overwrite a page the author wrote.
    pub fn insert(&mut self, mut page: Page) -> Result<(), String> {
        if self.home.is_empty() {
            return Err("the site has no home page yet -- point index at a page first".to_string());
        }
        // A generated page's key comes from `toc` in `oriondocs.toml`, also just a line in the
        // config, and likewise must not be allowed to write output outside the site directory.
        check_key(&page.key)?;
        page.output = output_of(&page.key, &self.home);
        let key = normalize(&page.key).unwrap_or_default();
        if self.by_key.contains_key(&key) {
            return Err(format!(
                "the site already has a page named \"{}\" -- choose another name for the TOC page (toc in oriondocs.toml)",
                page.key
            ));
        }
        let at = self.pages.len();
        self.by_key.insert(key.clone(), at);
        let stem = key.rsplit('/').next().unwrap_or(&key).to_string();
        self.by_stem.entry(stem).or_default().push(at);
        self.pages.push(page);
        Ok(())
    }

    /// Pages with colliding keys (keys)
    pub fn duplicates(&self) -> &[String] {
        &self.duplicates
    }

    /// Files under `pages/` that are not pages (relative to `pages/`)
    pub fn others(&self) -> &[String] {
        &self.others
    }

    /// Look up by normalized key
    pub fn by_key(&self, key: &str) -> Option<&Page> {
        self.by_key.get(key).map(|at| &self.pages[*at])
    }

    /// Look up by filename. Returns **all** candidates — when there are several, the author
    /// decides, rather than picking one for them
    pub fn by_stem(&self, stem: &str) -> Vec<&Page> {
        self.by_stem
            .get(stem)
            .map(|list| list.iter().map(|at| &self.pages[*at]).collect())
            .unwrap_or_default()
    }
}

/// Collect pages recursively. Directory entry order is nondeterministic; sorting is done
/// uniformly in [`Site::collect`]
fn walk(
    root: &Path,
    dir: &Path,
    into: &mut Vec<Page>,
    others: &mut Vec<String>,
) -> std::io::Result<()> {
    let entries = std::fs::read_dir(dir)?;
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        // Skip everything hidden: `.git` has no pages, and directories starting with `.` are mostly
        // generated by tools
        if name.starts_with('.') {
            continue;
        }
        // **Do not follow symlinks**: where a link points is the link's own business, and the
        // output path is built from the name seen at this level — following it could pull things
        // outside `pages/` into the site. To share content, use a real directory, or put the
        // shared directory inside `pages/`.
        let meta = match std::fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() {
            others.push(
                path.strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/"),
            );
            continue;
        }
        if meta.is_dir() {
            walk(root, &path, into, others)?;
            continue;
        }
        match key_of(root, &path) {
            Some(key) => into.push(Page {
                output: PathBuf::new(),
                source: path,
                key,
            }),
            // Record non-pages: this version doesn't copy them into the site, but the author
            // should know they put an image there
            None => others.push(
                path.strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/"),
            ),
        }
    }
    Ok(())
}

/// Key relative to `pages/`: suffix removed, `/`-separated
fn key_of(root: &Path, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(root).ok()?;
    let is_page = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| PAGE_SUFFIXES.contains(&ext));
    if !is_page {
        return None;
    }
    // Use `Path::components` rather than `replace('\\', "/")` on the whole string: on Unix a
    // backslash is an ordinary filename character, so after replacement `a\..\..\x` would become
    // `a/../../x` and the key would contain `..`. Only normal segments are accepted here;
    // segments that still contain backslashes are left for [`check_key`] to reject.
    let mut segments: Vec<String> = Vec::new();
    for component in relative.components() {
        match component {
            std::path::Component::Normal(part) => {
                segments.push(part.to_string_lossy().into_owned());
            }
            // CurDir / ParentDir / RootDir / Prefix should never appear after `strip_prefix`; if
            // one does, the path is abnormal and is not collected as a page.
            _ => return None,
        }
    }
    let key = segments.join("/");
    Some(strip_suffix(&key).to_string())
}
