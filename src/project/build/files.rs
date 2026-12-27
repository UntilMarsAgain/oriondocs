use std::path::Path;

use crate::project::{Project, ensure_dir, shown};
use crate::render::page;

pub(super) fn favicon(project: &Project, site_dir: &Path) -> Result<Option<String>, String> {
    copy_asset_into(
        project,
        site_dir,
        project.config.favicon.as_deref(),
        "favicon",
    )
}

/// The icon next to the site name in the header: same path as [`favicon`] — same config
/// shape, likewise copied into `assets/`, likewise returning the location relative to the
/// site root.
pub(super) fn logo(project: &Project, site_dir: &Path) -> Result<Option<String>, String> {
    copy_asset_into(project, site_dir, project.config.logo.as_deref(), "logo")
}

/// Copy a file referenced in the config into the output's `assets/`, and return its
/// **file name** (relative to the site root).
///
/// `favicon` and `logo` take the same path: read it in, copy it byte-for-byte into
/// `assets/`, and hand back only the file name (pages add a prefix based on their depth,
/// see [`assets_href`]). Writing it twice would duplicate both "error if unreadable" and
/// "copy bytes rather than reading as text" — and the latter was exactly the pitfall
/// where favicon only accepted `.svg` and failed outright on `.png`.
///
/// **Copy bytes**: both fields refer to images, and `.png` / `.ico` / `.gif` are binary;
/// `read_to_string` fails on them because they're not valid UTF-8, which broke the most
/// common use case.
pub(super) fn copy_asset_into(
    project: &Project,
    site_dir: &Path,
    configured: Option<&std::path::Path>,
    what: &str,
) -> Result<Option<String>, String> {
    let Some(configured) = configured else {
        return Ok(None);
    };
    let from = project.contained(configured, what)?;
    let name = configured
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or_else(|| format!("{what} is not a valid file name: {}", shown(configured)))?;
    let to = site_dir.join(page::ASSET_DIR).join(&name);
    if let Some(parent) = to.parent() {
        ensure_dir(parent)?;
    }
    // `assets/` is already the territory of files bundled with the site: a name clash is
    // only allowed for the **same** file (favicon and logo pointing to the same place);
    // otherwise a file name from the config would clobber something like `orionml.css`.
    if to.exists() {
        let old = std::fs::read(&to)
            .map_err(|error| format!("cannot read existing resource {}: {error}", shown(&to)))?;
        let new = std::fs::read(&from)
            .map_err(|error| format!("cannot read {what} {}: {error}", shown(&from)))?;
        if old != new {
            return Err(format!(
                "{what} has the same name as a site-bundled resource; refusing to overwrite: {}",
                shown(&to)
            ));
        }
        return Ok(Some(crate::support::url::encode_href(&name)));
    }
    std::fs::copy(&from, &to)
        .map_err(|error| format!("cannot read {what} {}: {error}", shown(&from)))?;
    // Return only the **file name**: the config gives a path relative to the project,
    // while in the output it lives under `assets/`
    Ok(Some(crate::support::url::encode_href(&name)))
}

/// The lines for the header and footer — the single-line fields in the config, passed
/// through as-is.
/// `nav` is the copy for this page (which item is the current page differs per page);
/// `logo` is the address of the icon next to the site name (**already prefixed for this
/// page's depth**)
///
/// `footer` is parsed once with `parser` as orionml, so `footer` can contain orionml
/// syntax such as `::note`, `[[internal links]]`, `**bold**`, etc.; the parsed HTML is
/// stored in `copyright_html`, while the raw text remains in `copyright` as a fallback.
pub(super) fn copy_override(project: &Project, site_dir: &Path) -> Result<(), String> {
    let Some(configured) = project.config.override_dir.as_deref() else {
        return Ok(());
    };
    let from = project.contained(configured, "override_dir")?;
    if !from.exists() {
        return Ok(());
    }
    copy_dir_all(&from, site_dir).map_err(|error| format!("cannot copy override: {error}"))
}

/// Recursively copy all files from one directory to another (preserving structure, overwriting duplicates)
pub(super) fn copy_dir_all(from: &Path, to: &Path) -> std::io::Result<()> {
    if !to.exists() {
        std::fs::create_dir_all(to)?;
    }
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let src = entry.path();
        let dst = to.join(entry.file_name());
        // The override layer doesn't follow symlinks either: the output root is served
        // directly by the HTTP server, and a link pointing outside would mount the
        // outside into the site.
        let meta = std::fs::symlink_metadata(&src)?;
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            copy_dir_all(&src, &dst)?;
        } else {
            std::fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}
