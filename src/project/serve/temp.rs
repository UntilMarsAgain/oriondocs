use std::path::PathBuf;

/// Temporary directory used for this preview
///
/// **Not in the project's `build/`**: work-in-progress preview output should not be treated as an
/// artifact, and `--clean` would wipe the last good build.
///
/// The directory name includes a pid, so multiple previews (including two terminals at once) do
/// not interfere. Because of that, **it stays in the temp directory when the process is killed**:
/// the next run has a different pid and won't collide; the `exists` cleanup below only removes
/// an old directory whose pid happened to be reused by the system. You can also `rm -rf` it
/// yourself if you want it cleaned up.
pub(super) fn temp_dir() -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join(preview_name());
    if dir.exists() {
        std::fs::remove_dir_all(&dir)
            .map_err(|error| format!("cannot clean {}: {error}", dir.display()))?;
    }
    crate::project::ensure_dir(&dir)?;
    // The preview directory holds the whole site's content: other users on the same machine
    // should not be able to read it. umask only guarantees it is no wider than 0700; tighten it
    // explicitly here.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))
            .map_err(|error| format!("cannot set permissions on {}: {error}", dir.display()))?;
    }
    Ok(dir)
}

/// What the preview temp directory is called for this run
///
/// **ASCII only in the name** — the path from `std::env::temp_dir()` can be reinterpreted by the
/// system using its own encoding in some environments (old Windows, non-UTF-8 locales, mounts with
/// escaping); non-ASCII characters in the middle are most likely to turn into mojibake at that
/// step, so `exists` and `remove_dir_all` would not refer to the same directory. This directory
/// name has no value for humans; `oriondocs-preview-` already makes clear whose it is
pub(super) fn preview_name() -> String {
    format!("oriondocs-preview-{}", std::process::id())
}

/// The preview cache directory: one more level under the temp directory, with each build in its
/// own subdirectory
///
/// **This extra level is for switching roots** — `http` takes a [`http::Root`] whose target can
/// be changed, and it points at one of the subdirectories in this level. When a build finishes,
/// the pointer moves to that subdirectory.
pub(super) fn cache_dir() -> Result<PathBuf, String> {
    let cache = temp_dir()?.join("cache");
    crate::project::ensure_dir(&cache)?;
    Ok(cache)
}
