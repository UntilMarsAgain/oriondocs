//! Loading the project's template page directory.
//!
//! Standard library templates live in the `orionml` library and are already included in the
//! default `Parser`; this module only layers the project's `templates/` on top. Each
//! `*.orionml` file in the directory is a template page, with its key normalized by
//! [`orionml::template::pages::page_key`] (lowercase, whitespace removed, `template:` prefix stripped).

use std::collections::HashSet;
use std::path::Path;

use orionml::template::pages::{MemoryTemplates, TemplatePages, page_key};

/// The suffix for template page files. Only files with this suffix in the directory are template pages; other files are ignored.
pub const TEMPLATE_SUFFIX: &str = "orionml";

/// Read a directory into a template page table: `<dir>/<name>.orionml` is that page.
///
/// The `Err` message is meant for humans (which file could not be read, which two names
/// collided), because a half-read template page table would only make `::that-name` report
/// "unknown block", while the real problem is on the filesystem side.
pub fn template_pages(dir: &Path) -> Result<TemplatePages, String> {
    let entries = std::fs::read_dir(dir).map_err(|error| {
        format!(
            "cannot read template page directory {}: {error}",
            dir.display()
        )
    })?;

    // Directory listings have no guaranteed order; sort them — stable output makes diffs meaningful
    let mut paths: Vec<_> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == TEMPLATE_SUFFIX))
        .collect();
    paths.sort();

    let mut pages = MemoryTemplates::new();
    let mut seen: HashSet<String> = HashSet::new();
    for path in paths {
        // Same rule as site scanning: do not follow symlinks. Template pages are part of the
        // project, and a link pointing to `~/.ssh` should not be read into the output just
        // because of a `build`.
        let meta = std::fs::symlink_metadata(&path)
            .map_err(|error| format!("cannot read template page {}: {error}", path.display()))?;
        if !meta.file_type().is_file() {
            continue;
        }

        let Some(stem) = path
            .file_stem()
            .map(|name| name.to_string_lossy().into_owned())
        else {
            continue;
        };
        let Some(key) = page_key(&stem) else {
            return Err(format!("invalid template page name: {}", path.display()));
        };
        let text = crate::support::limits::read_text(&path)?;
        // Two files differing only in case must not silently overwrite each other.
        if !seen.insert(key.clone()) {
            return Err(format!(
                "duplicate template page name: `{key}` appears more than once (case-insensitive; last read from {})",
                path.display()
            ));
        }
        pages.insert(&key, text);
    }

    tracing::debug!(dir = %dir.display(), pages = seen.len(), "template page directory loaded");

    Ok(pages.into_pages())
}
