//! `oriondocs repair` — restore the built-in site template and frontend assets.
//!
//! The site treats `template.html` and the three files under `assets/` as editable
//! source. Use this command when you've broken them, deleted them, or want to return
//! to factory settings:
//!
//! - `template.html` returns to the project root;
//! - `assets/orionml.css`, `assets/site.css`, and `assets/orionml.js` return to `assets/`;
//! - files that already exist are first renamed to `.bak` (if `.bak` already exists,
//!   use `.bak.1`, `.bak.2`, ...), never overwritten directly.
//!
//! This restores the built-in files; it does not switch to built-in mode. Built-in
//! mode is handled by `build --builtin`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use tracing::info;

use crate::project::{Project, ensure_dir, shown};
use crate::render::page::{ASSET_DIR, CORE_CSS, SCRIPT_FILE, SITE_CSS, SiteFiles, TEMPLATE_FILE};

pub fn run() -> Result<(), String> {
    let project = Project::open()?;
    let files = SiteFiles::embedded();
    let mut written = 0usize;

    restore(
        &project,
        Path::new(TEMPLATE_FILE),
        "template.html",
        files.template.as_bytes(),
        &mut written,
    )?;
    restore(
        &project,
        &Path::new(ASSET_DIR).join(CORE_CSS),
        "assets/orionml.css",
        files.core_css.as_bytes(),
        &mut written,
    )?;
    restore(
        &project,
        &Path::new(ASSET_DIR).join(SITE_CSS),
        "assets/site.css",
        files.site_css.as_bytes(),
        &mut written,
    )?;
    restore(
        &project,
        &Path::new(ASSET_DIR).join(SCRIPT_FILE),
        "assets/orionml.js",
        files.script.as_bytes(),
        &mut written,
    )?;

    info!(
        root = %project.root.display(),
        files = written,
        "Site template and frontend assets restored"
    );
    Ok(())
}

fn restore(
    project: &Project,
    relative: &Path,
    what: &str,
    content: &[u8],
    written: &mut usize,
) -> Result<(), String> {
    let path = project.contained(relative, what)?;
    if let Some(parent) = path.parent() {
        ensure_dir(parent)?;
    }
    if path.exists() {
        let backup = backup_path(&path)?;
        std::fs::rename(&path, &backup)
            .map_err(|error| format!("Cannot back up {}: {error}", shown(&path)))?;
        info!(from = %path.display(), to = %backup.display(), "Backed up old file");
    }
    std::fs::write(&path, content)
        .map_err(|error| format!("Cannot write {}: {error}", shown(&path)))?;
    *written += 1;
    Ok(())
}

/// `.bak`, or `.bak.1`, `.bak.2`, ... if it already exists — never overwrite the
/// previous backup.
fn backup_path(path: &Path) -> Result<PathBuf, String> {
    let mut candidate = OsString::from(path.as_os_str());
    candidate.push(".bak");
    let mut candidate = PathBuf::from(candidate);
    let mut suffix = 0usize;
    while candidate.exists() {
        suffix += 1;
        candidate = PathBuf::from(format!("{}.bak.{suffix}", path.display()));
        if suffix > 9999 {
            return Err(format!(
                "Ran out of backup file names for {}",
                path.display()
            ));
        }
    }
    Ok(candidate)
}
