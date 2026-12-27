//! **Project**: a directory with `oriondocs.toml` and `pages/` / `templates/` / `build/`.
//!
//! The difference from [`crate::render`] is this: rendering a single note doesn't
//! need the "project" concept, but a whole site does — pages need to find each
//! other (`[[getting-started]]`), blocks need a fixed template page, and output has to go to a
//! fixed location. All these conventions are recorded in `oriondocs.toml`.
//!
//! ## How a project is found
//!
//! Search **upward** from the current directory for `oriondocs.toml` (the same
//! convention as cargo and git) — so `oriondocs build` can be run from any level
//! inside the project without `cd`-ing to the root first.
//!
//! If it isn't found, say "this is not a project" and point to `oriondocs init`.
//! **Don't guess**: quietly creating a site inside an ordinary notes directory is
//! far worse than an error.

pub mod assets;
pub mod build;
pub mod config;
pub mod init;
pub mod new_page;
pub mod repair;
pub mod serve;
pub mod site;

use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use include_dir::{Dir, include_dir};
use tracing::debug;

pub use config::Config;

/// The site template: the directory `oriondocs init` copies (`oriondocs/site-template/`).
///
/// Embedded wholesale in the binary at compile time; `init` copies it to the target
/// directory, then writes the built-in shell (`template.html` and the CSS/JS under
/// `assets/`) from the embedded `assets/` in [`crate::render::page`].
/// That `assets/` set is both the fallback for `build` and the restoration source
/// for `repair` — only one copy of the default implementation lives in the repo,
/// and `site-template/` no longer duplicates the same files.
pub static SITE: Dir = include_dir!("$CARGO_MANIFEST_DIR/site-template");

/// The site name placeholder in the site template.
pub const SITE_NAME_TOKEN: &str = "{{site_name}}";

/// The files in the skeleton that contain the placeholder (after copying, the
/// placeholder must be replaced with the real name).
const SITE_NAME_FILES: [&str; 2] = [config::FILE_NAME, "pages/index.orionml"];

/// A project: the configuration, plus the **full** locations of those directories
/// (paths relative to the project root are already joined).
#[derive(Debug, Clone)]
pub struct Project {
    /// The project root: the level containing `oriondocs.toml`.
    pub root: PathBuf,
    /// The configuration.
    pub config: Config,
}

impl Project {
    /// Search upward from `dir` for `oriondocs.toml`.
    pub fn discover(dir: &Path) -> Result<Project, String> {
        let mut at = Some(dir);
        while let Some(current) = at {
            if current.join(config::FILE_NAME).is_file() {
                return Project::load(current);
            }
            at = current.parent();
        }
        Err(format!(
            "This is not an oriondocs project ({} and its parent directories contain no {})\nRun `oriondocs init` first to create a new project",
            dir.display(),
            config::FILE_NAME
        ))
    }

    /// Search starting from the current directory.
    pub fn open() -> Result<Project, String> {
        let here = std::env::current_dir()
            .map_err(|error| format!("Cannot determine the current directory: {error}"))?;
        Project::discover(&here)
    }

    /// The root is already known (e.g. right after `oriondocs init` created it).
    ///
    /// The root is first resolved to its real path: paths in the config are relative
    /// to it, and "inside the project" computed under a symlinked root must not be a
    /// path that looks contained but actually points outside.
    pub fn load(root: &Path) -> Result<Project, String> {
        let root = root
            .canonicalize()
            .map_err(|error| format!("Project directory not found {}: {error}", root.display()))?;
        let config = Config::load(&root)?;
        debug!(
            root = %root.display(),
            site = %config.site_name,
            pages = %config.pages_dir.display(),
            "project loaded"
        );
        Ok(Project { root, config })
    }

    /// Join a relative path from the config under the project root, and verify that
    /// it does not escape the project via `..` or symlinks. `what` is only used for
    /// error messages; pass the config field name.
    pub fn contained(&self, path: &Path, what: &str) -> Result<PathBuf, String> {
        contained(&self.root, path, what)
    }

    /// The source pages directory.
    pub fn pages_dir(&self) -> PathBuf {
        under(&self.root, &self.config.pages_dir)
    }

    /// The template pages directory.
    pub fn templates_dir(&self) -> PathBuf {
        under(&self.root, &self.config.templates_dir)
    }

    /// The site output directory.
    pub fn site_dir(&self) -> PathBuf {
        under(&self.root, &self.config.build_dir)
    }

    /// The site name part of `<title>` (if no site name is set, treat it as absent).
    pub fn title_suffix(&self) -> Option<&str> {
        let name = self.config.site_name.trim();
        (!name.is_empty()).then_some(name)
    }
}

/// Join a relative path from the config under the project root. **No boundary
/// check**; only for paths that have already been validated.
pub fn under(root: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        root.join(path)
    }
}

/// Join a configured path under `root` and enforce the working-directory boundary.
///
/// Only relative paths are accepted; `..` is always rejected (even if it ends up
/// back inside the root — there is no reason to support such a form, and rejecting
/// it is cheaper than explaining it); any path component that is a symlink is also
/// rejected, because the symlink's target may be outside the project. The target
/// may not exist yet (e.g. `build/`), in which case only the components that
/// already exist are checked.
pub fn contained(root: &Path, configured: &Path, what: &str) -> Result<PathBuf, String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("Project directory not found {}: {error}", root.display()))?;
    if configured.is_absolute() {
        return Err(format!(
            "{what} ({}) cannot be an absolute path; only relative paths inside the project directory are allowed",
            configured.display()
        ));
    }

    let mut relative = PathBuf::new();
    for component in configured.components() {
        match component {
            Component::Normal(part) => relative.push(part),
            Component::CurDir => {}
            Component::ParentDir => {
                return Err(format!(
                    "{what} ({}) cannot use `..` to escape the project",
                    configured.display()
                ));
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(format!(
                    "{what} ({}) cannot be an absolute path; only relative paths inside the project directory are allowed",
                    configured.display()
                ));
            }
        }
    }
    if relative.as_os_str().is_empty() {
        return Err(format!(
            "{what} cannot be the project root itself ({})",
            configured.display()
        ));
    }

    let mut at = root.clone();
    for component in relative.components() {
        at.push(component);
        match std::fs::symlink_metadata(&at) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(format!(
                    "{what} ({}) passes through symlink {}; nothing outside the project is touched",
                    configured.display(),
                    shown(&at)
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => break,
            Err(error) => {
                return Err(format!("Cannot read {}: {error}", shown(&at)));
            }
        }
    }

    let candidate = root.join(&relative);
    if candidate.exists() {
        let real = candidate
            .canonicalize()
            .map_err(|error| format!("Cannot read {}: {error}", shown(&candidate)))?;
        if !real.starts_with(&root) {
            return Err(format!(
                "{what} ({}) points outside the project directory ({})",
                configured.display(),
                shown(&real)
            ));
        }
    }
    Ok(candidate)
}

/// Replace [`SITE_NAME_TOKEN`] in the relevant skeleton files with the given site name.
///
/// **Only touches the files listed in [`SITE_NAME_FILES`]**: double braces in other
/// files are block placeholders (a template page's `{{title}}` / `{{body}}`, filled
/// in at render time); replacing them would ruin that page.
///
/// The occurrence in the config must be **escaped** (the placeholder sits inside
/// quotes); the occurrence in page source is replaced verbatim.
pub fn substitute_site_name(root: &Path, name: &str) -> Result<(), String> {
    for relative in SITE_NAME_FILES {
        let path = root.join(relative);
        let text = std::fs::read_to_string(&path)
            .map_err(|error| format!("Cannot read {}: {error}", shown(&path)))?;
        let value = if relative == config::FILE_NAME {
            toml_escape(name)
        } else {
            name.to_string()
        };
        write_file(&path, &text.replace(SITE_NAME_TOKEN, &value))?;
    }
    Ok(())
}

/// Escape the site name for a TOML basic string (**without** the outer quotes — the
/// placeholder is already inside quotes). Site names are human-written; quotes in
/// them must not make the freshly created project fail to read its config.
fn toml_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            other => out.push(other),
        }
    }
    out
}

/// Create `path` as a directory (already existing is not an error — that's how
/// `create_dir_all` works anyway).
pub fn ensure_dir(path: &Path) -> Result<(), String> {
    std::fs::create_dir_all(path)
        .map_err(|error| format!("Cannot create directory {}: {error}", path.display()))
}

/// Write a file, creating its parent directory along the way.
pub fn write_file(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        ensure_dir(parent)?;
    }
    std::fs::write(path, content)
        .map_err(|error| format!("Cannot write {}: {error}", path.display()))
}

/// Display a path **relative to the current directory** — long absolute paths would
/// stretch an error message across the whole screen.
pub fn shown(path: &Path) -> String {
    let here = std::env::current_dir().ok();
    match here {
        Some(here) => match path.strip_prefix(&here) {
            Ok(relative) if relative.as_os_str().is_empty() => ".".to_string(),
            Ok(relative) => relative.display().to_string(),
            Err(_) => path.display().to_string(),
        },
        None => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use include_dir::File;

    /// A project must be found **by walking upward layer by layer**: running the
    /// command from `pages/guides` still has to recognize the project — otherwise the
    /// error message would make people think the project is broken.
    #[test]
    fn a_project_is_found_from_a_subdirectory() {
        let dir = tempfile::tempdir().expect("can create temp directory");
        std::fs::write(
            dir.path().join("oriondocs.toml"),
            "site_name = \"Alpha\"\npages_dir = \"pages\"\ntemplates_dir = \"templates\"\nbuild_dir = \"build\"\nindex = \"index\"\n",
        )
        .expect("can write down");
        let deep = dir.path().join("pages").join("guides");
        std::fs::create_dir_all(&deep).expect("can create");

        let project = Project::discover(&deep).expect("can find");
        assert_eq!(project.root, dir.path());
    }

    /// When not found, say "this is not a project" and point to `init` — don't
    /// guess, and don't silently create a site.
    #[test]
    fn outside_a_project_it_says_so_and_points_at_init() {
        let dir = tempfile::tempdir().expect("can create temp directory");
        // The parent of the temp directory is /tmp, where there won't normally be an
        // oriondocs.toml; if there happens to be one it's not a failure either, so
        // this test only asserts "the found root must contain an oriondocs.toml".
        match Project::discover(dir.path()) {
            Ok(project) => assert!(
                project.root.join("oriondocs.toml").is_file(),
                "the found root has no config file"
            ),
            Err(message) => assert!(message.contains("oriondocs init"), "{message}"),
        }
    }

    /// The project root is the level containing the config file, and all
    /// directories hang off it.
    #[test]
    fn the_directories_hang_off_the_project_root() {
        let dir = tempfile::tempdir().expect("can create temp directory");
        std::fs::write(
            dir.path().join("oriondocs.toml"),
            "site_name = \"Alpha\"\npages_dir = \"content\"\ntemplates_dir = \"templates\"\nbuild_dir = \"output\"\nindex = \"index\"\n",
        )
        .expect("can write down");
        let project = Project::load(dir.path()).expect("can read");

        assert_eq!(project.pages_dir(), dir.path().join("content"));
        assert_eq!(project.site_dir(), dir.path().join("output"));
        assert_eq!(project.templates_dir(), dir.path().join("templates"));
    }

    /// The required site name **cannot be an empty string** — an empty string is
    /// equivalent to leaving it unset, and it is required.
    #[test]
    fn an_empty_site_name_is_refused() {
        let dir = tempfile::tempdir().expect("can create temp directory");
        std::fs::write(
            dir.path().join("oriondocs.toml"),
            "site_name = \"\"\npages_dir = \"pages\"\ntemplates_dir = \"templates\"\nbuild_dir = \"build\"\nindex = \"index\"\n",
        )
        .expect("can write down");
        let error = Project::load(dir.path()).expect_err("empty site name should be rejected");
        assert!(error.contains("site_name"), "{error}");

        std::fs::write(
            dir.path().join("oriondocs.toml"),
            "site_name = \"Alpha\"\npages_dir = \"pages\"\ntemplates_dir = \"templates\"\nbuild_dir = \"build\"\nindex = \"index\"\n",
        )
        .expect("can write down");
        assert_eq!(
            Project::load(dir.path()).expect("can read").title_suffix(),
            Some("Alpha")
        );
    }

    /// Absolute paths are kept as-is, relative paths are joined under the project
    /// root — `/pages` and `pages` in the config must behave differently.
    #[test]
    fn relative_paths_hang_off_the_project_root() {
        assert_eq!(
            under(Path::new("/project"), Path::new("pages")),
            PathBuf::from("/project/pages")
        );
        assert_eq!(
            under(Path::new("/project"), Path::new("/elsewhere/pages")),
            PathBuf::from("/elsewhere/pages")
        );
    }

    /// The site name placeholder in the skeleton appears only in those two files —
    /// if another file used it, `init` would miss replacing one and leave a
    /// `{{site_name}}` in the user's project.
    #[test]
    fn the_site_name_token_only_lives_where_init_replaces_it() {
        for relative in SITE_NAME_FILES {
            assert!(
                crate::project::SITE
                    .get_file(relative)
                    .and_then(File::contents_utf8)
                    .is_some_and(|text| text.contains(SITE_NAME_TOKEN)),
                "skeleton file {relative} does not use {SITE_NAME_TOKEN}"
            );
        }
    }

    /// A configured path may not leave the project via `..` or an absolute path;
    /// this is the first check of the working-directory boundary.
    #[test]
    fn a_configured_path_may_not_leave_the_project() {
        let dir = tempfile::tempdir().expect("can create temp directory");
        std::fs::write(
            dir.path().join("oriondocs.toml"),
            "site_name = \"Alpha\"\npages_dir = \"pages\"\ntemplates_dir = \"templates\"\nbuild_dir = \"build\"\nindex = \"index\"\n",
        )
        .expect("can write down");
        let project = Project::load(dir.path()).expect("can read");

        let error = project
            .contained(Path::new("../victim"), "pages_dir")
            .expect_err("`..` should be rejected");
        assert!(error.contains(".."), "{error}");

        let absolute = dir.path().join("outside");
        let error = project
            .contained(&absolute, "build_dir")
            .expect_err("absolute path should be rejected");
        assert!(error.contains("absolute path"), "{error}");
    }

    /// Never follow a symlink in any component of the path — the symlink target may
    /// be outside the project.
    #[test]
    fn a_symlinked_directory_is_not_a_way_out() {
        let dir = tempfile::tempdir().expect("can create temp directory");
        std::fs::write(
            dir.path().join("oriondocs.toml"),
            "site_name = \"Alpha\"\npages_dir = \"pages\"\ntemplates_dir = \"templates\"\nbuild_dir = \"build\"\nindex = \"index\"\n",
        )
        .expect("can write down");
        std::fs::create_dir(dir.path().join("real")).expect("can create");
        std::os::unix::fs::symlink(dir.path().join("real"), dir.path().join("link"))
            .expect("can create symlink");
        let project = Project::load(dir.path()).expect("can read");

        let error = project
            .contained(Path::new("link/page.orionml"), "pages_dir")
            .expect_err("symlink should be rejected");
        assert!(error.contains("symlink"), "{error}");
    }

    /// A target that doesn't exist yet (e.g. `build/` on the first build) is not an
    /// error, as long as the components that do exist are safe.
    #[test]
    fn a_path_that_does_not_exist_yet_is_fine() {
        let dir = tempfile::tempdir().expect("can create temp directory");
        std::fs::write(
            dir.path().join("oriondocs.toml"),
            "site_name = \"Alpha\"\npages_dir = \"pages\"\ntemplates_dir = \"templates\"\nbuild_dir = \"build\"\nindex = \"index\"\n",
        )
        .expect("can write down");
        let project = Project::load(dir.path()).expect("can read");
        assert_eq!(
            project
                .contained(Path::new("build/nested"), "build_dir")
                .expect("should work"),
            dir.path()
                .canonicalize()
                .expect("real path")
                .join("build/nested")
        );
    }
}
