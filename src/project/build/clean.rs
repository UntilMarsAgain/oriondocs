use std::path::{Component, Path, PathBuf};

use crate::project::{Project, shown};
use tracing::debug;

/// Build into a **temporary directory alongside the final directory**: on the same
/// filesystem, `rename` is atomic.
pub(super) fn staging_dir(site_dir: &Path) -> Result<PathBuf, String> {
    let parent = site_dir
        .parent()
        .ok_or_else(|| format!("site_dir（{}）没有上一级目录", shown(site_dir)))?;
    // Use only ASCII in the name and don't include the output directory name: `build_dir`
    // may be written in Chinese by the user, but the temporary directory isn't shown to
    // anyone, so there's no need for it to become non-ASCII too.
    Ok(parent.join(format!(".oriondocs-tmp-{}", std::process::id())))
}

/// Swap the built temporary directory into the final directory.
///
/// Order: rename the old directory to a backup → rename the temporary directory to the
/// final location → delete the backup. If the second step fails, rename the backup back,
/// so a "failure" never leaves half a site or loses the old site.
pub(super) fn swap_into_place(staging: &Path, site_dir: &Path) -> Result<(), String> {
    if !staging.is_dir() {
        return Err(format!("临时产物目录不在（{}）", shown(staging)));
    }
    let parent = site_dir
        .parent()
        .ok_or_else(|| format!("site_dir（{}）没有上一级目录", shown(site_dir)))?;
    let backup = parent.join(format!(".oriondocs-old-{}", std::process::id()));
    remove_any(&backup);

    let had_old = site_dir.exists();
    if had_old {
        std::fs::rename(site_dir, &backup)
            .map_err(|error| format!("挪不开旧站点 {}：{error}", shown(site_dir)))?;
    }
    if let Err(error) = std::fs::rename(staging, site_dir) {
        // Rename failed: move the old site back, then return the error
        if had_old {
            let _ = std::fs::rename(&backup, site_dir);
        }
        return Err(format!(
            "换不了站点目录 {}：{error}（旧站点已尽量还原）",
            shown(site_dir)
        ));
    }
    if had_old {
        remove_any(&backup);
    }
    Ok(())
}

/// Delete a file or directory; don't care what it is or whether it no longer exists
pub(super) fn remove_any(path: &Path) {
    if path.is_dir() {
        let _ = std::fs::remove_dir_all(path);
    } else if path.exists() {
        let _ = std::fs::remove_file(path);
    }
}

/// Final-directory checks for `build`: replacing an entire directory makes it even more
/// important not to delete the wrong place than with `--clean`.
///
/// **`site_dir` is a single line in the config**; one typo could make this command
/// delete an entire project — or even an entire directory outside the project. So this
/// isn't a casual "check"; it enforces:
///
/// - By default it **must** be strictly inside the project root, and must not be the
///   content/template directory or a subdirectory of either;
/// - Regardless of who calls it, it must not be an **ancestor** of the project root,
///   content, or templates, nor `/`, `$HOME`, or the system temporary directory itself;
/// - Before comparing, normalize lexically and resolve symlinks for existing parts;
///   compare real paths, not literal ones.
///
/// `allow_outside` is only for `serve` (which builds a preview cache inside the system
/// temporary directory). The command-line `build` can never get this switch.
pub(super) fn check_clean(
    project: &Project,
    site_dir: &Path,
    allow_outside: bool,
) -> Result<(), String> {
    let site_dir = real_path(site_dir);
    let root = real_path(&project.root);
    let pages = real_path(&project.pages_dir());
    let templates = real_path(&project.templates_dir());

    if !allow_outside {
        if site_dir == root || !site_dir.starts_with(&root) {
            return Err(format!(
                "site_dir（{}）必须在项目目录（{}）里面，且不能就是项目根 —— \
                 `build` 会整目录替换它",
                shown(&site_dir),
                shown(&root)
            ));
        }
        for (what, keep) in [("正文", &pages), ("模板", &templates)] {
            if site_dir == *keep || site_dir.starts_with(keep) {
                return Err(format!(
                    "site_dir（{}）不能是{what}目录或它的子目录 —— 替换它会连内容一起删掉",
                    shown(&site_dir)
                ));
            }
        }
    }

    // These locations should not be cleaned even if the caller allows "outside the project".
    if site_dir.parent().is_none() {
        return Err(format!(
            "site_dir（{}）是根目录，拒绝替换",
            shown(&site_dir)
        ));
    }
    for (what, keep) in [("项目根", &root), ("正文", &pages), ("模板", &templates)] {
        if keep.starts_with(&site_dir) {
            return Err(format!(
                "site_dir（{}）是{what}目录的上一层 —— 替换它会连内容一起删掉",
                shown(&site_dir)
            ));
        }
    }
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from)
        && real_path(&home) == site_dir
    {
        return Err("site_dir 指向家目录，拒绝替换".to_string());
    }
    if real_path(&std::env::temp_dir()) == site_dir {
        return Err("site_dir 指向系统临时目录本身，拒绝替换".to_string());
    }
    Ok(())
}

/// Verify before deleting: both `serve`'s temporary directory and `build_into`'s direct-write path go through here
pub(super) fn clean(project: &Project, site_dir: &Path, allow_outside: bool) -> Result<(), String> {
    check_clean(project, site_dir, allow_outside)?;
    if site_dir.exists() {
        std::fs::remove_dir_all(site_dir)
            .map_err(|error| format!("清不了 {}：{error}", shown(site_dir)))?;
        debug!(dir = shown(site_dir), "已清空产物目录");
    }
    Ok(())
}

/// Lexical normalization + symlink resolution for the existing portion.
///
/// `a/../b` and `b` must compare as the same thing; when `build` is a symlink pointing
/// elsewhere, compare by where it actually points. Non-existent trailing components are
/// appended literally — that is exactly the directory `build` is going to create.
pub(super) fn real_path(path: &Path) -> PathBuf {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };
    let mut lexical = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                lexical.pop();
            }
            other => lexical.push(other.as_os_str()),
        }
    }
    // Canonicalize the deepest existing layer, then append the remaining tail
    let mut probe = lexical.clone();
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    while !probe.exists() {
        match probe.file_name() {
            Some(name) => {
                tail.push(name.to_os_string());
                probe.pop();
            }
            None => break,
        }
    }
    let mut out = std::fs::canonicalize(&probe).unwrap_or(probe);
    for name in tail.iter().rev() {
        out.push(name);
    }
    out
}
