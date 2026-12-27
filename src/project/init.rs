//! `oriondocs init` — create a project skeleton.
//!
//! The skeleton is the [`crate::project::SITE`] directory (`oriondocs/site-template/`),
//! embedded in the binary at compile time. `init` copies it over, then writes
//! `template.html` and the three frontend assets under `assets/` from the
//! compile-time embedded default shell. The skeleton no longer duplicates these
//! built-in files; to change the default shell, just edit `assets/` at the
//! repository root.
//!
//! The result is a **directory you can build immediately**: the home page, an
//! example page, and a template page are all there, so the first
//! `oriondocs build` produces a presentable site.
//!
//! ## Only works in an empty directory
//!
//! If the target directory contains anything at all (including hidden files), it
//! **errors out** — no overwriting, no merging, no prompting.
//! "Quietly overwriting someone else's files" is the kind of damage nobody can
//! trace afterward, and asking "continue?" is far too easy to get wrong here —
//! and once you answer wrong, there's no getting it back. To init into an existing
//! directory, empty it yourself first.

use std::path::{Path, PathBuf};

use crate::cli::options::Init;
use crate::project::{SITE, ensure_dir, shown, substitute_site_name, write_file};
use crate::render::page::{SiteFiles, TEMPLATE_FILE, copy_assets_with};

use tracing::info;

/// The empty output directory in the skeleton. **Not in the template directory** —
/// neither git nor `include_dir!` can carry empty directories, and `build` creates
/// it on its own anyway; creating it here just makes the directory structure obvious
/// at a glance.
const SITE_DIR_NAME: &str = "build";

/// `oriondocs init`: copy the skeleton into the target directory, then fill in the
/// site name.
///
/// **Renaming happens after copying, and only touches the copied files** — the
/// original skeleton is embedded in the binary; if it were modified, the second
/// `oriondocs init` would get the already-renamed skeleton: the placeholder would be
/// gone and the new project would carry the previous project's name.
pub fn run(options: &Init) -> Result<(), String> {
    let root = options.dir.clone().unwrap_or_else(|| PathBuf::from("."));
    check_empty(&root)?;

    // Site name: use the given one, or fall back to the directory name
    // (except for nameless paths like `.` or `/`).
    let name = options
        .name
        .clone()
        .or_else(|| {
            root.file_name()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .filter(|name| !name.is_empty() && name != ".")
        .unwrap_or_else(|| "我的站点".to_string());

    ensure_dir(&root)?;
    copy_template(&root)?;
    // What was copied is the **original** skeleton, which contains the site name
    // placeholder — replace it with the real name.
    substitute_site_name(&root, &name)?;
    ensure_dir(&root.join(SITE_DIR_NAME))?;

    info!("建了 {}（站点名：{name}）", shown(&root));
    info!("下一步：cd 到那里，`oriondocs new page`，然后 `oriondocs build`");
    Ok(())
}

/// The target directory must be empty or not exist at all.
fn check_empty(root: &Path) -> Result<(), String> {
    if !root.exists() {
        return Ok(());
    }
    if !root.is_dir() {
        return Err(format!("{} 不是一个目录", shown(root)));
    }
    let mut names: Vec<String> = std::fs::read_dir(root)
        .map_err(|error| format!("读不了 {}：{error}", shown(root)))?
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    if names.is_empty() {
        return Ok(());
    }
    names.sort();
    // List only a few: no need to dump every file in a directory with dozens of them.
    let shown_names = names.iter().take(5).cloned().collect::<Vec<_>>().join("、");
    let more = names.len().saturating_sub(5);
    Err(format!(
        "{} 里已经有东西了（{}{}）\n`oriondocs init` 要一个空目录 —— 建错了地方就换个目录名再来",
        shown(root),
        shown_names,
        if more > 0 {
            format!(" 等 {more} 个")
        } else {
            String::new()
        }
    ))
}

/// Copy `oriondocs/site-template/` to `root`, then write out the compile-time
/// embedded default shell and frontend assets.
fn copy_template(root: &Path) -> Result<(), String> {
    SITE.extract(root)
        .map_err(|error| format!("拷不出站点骨架：{error}"))?;
    let files = SiteFiles::embedded();
    write_file(&root.join(TEMPLATE_FILE), &files.template)?;
    copy_assets_with(&files, root)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{Config, SITE_NAME_TOKEN, site::Site};

    /// An empty directory plus one run of init.
    fn init_at(dir: &Path, name: Option<&str>) -> Result<(), String> {
        run(&Init {
            dir: Some(dir.to_path_buf()),
            name: name.map(str::to_string),
        })
    }

    /// How the copied skeleton looks: the directory structure is intact, nothing
    /// added and nothing missing.
    #[test]
    fn the_skeleton_lands_whole() {
        let dir = tempfile::tempdir().expect("造得出临时目录");
        init_at(dir.path(), None).expect("建得出");

        for path in [
            "oriondocs.toml",
            ".gitignore",
            "pages/index.orionml",
            "templates/example.orionml",
            "template.html",
            "assets/logo.svg",
            "assets/orionml.css",
            "assets/site.css",
            "assets/orionml.js",
            "build",
        ] {
            assert!(dir.path().join(path).exists(), "少了 {path}");
        }
        // Anything not in the skeleton should not be created by init either: the
        // root has exactly the config, the template, and four directories.
        let top: Vec<String> = std::fs::read_dir(dir.path())
            .expect("读得动")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(top.len(), 7, "根上多了或少了东西：{top:?}");
    }

    /// The skeleton no longer duplicates the built-in shell and frontend assets;
    /// `init` writes them from the compile-time embedded defaults.
    #[test]
    fn init_writes_the_embedded_shell_files() {
        let dir = tempfile::tempdir().expect("造得出临时目录");
        init_at(dir.path(), None).expect("建得出");

        let files = SiteFiles::embedded();
        assert_eq!(
            std::fs::read_to_string(dir.path().join("template.html")).expect("读得动"),
            files.template
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("assets/orionml.css")).expect("读得动"),
            files.core_css
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("assets/site.css")).expect("读得动"),
            files.site_css
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("assets/orionml.js")).expect("读得动"),
            files.script
        );
    }

    /// The output of init must actually build — if a block name or argument in the
    /// skeleton changes, this test goes red first.
    #[test]
    fn the_skeleton_pages_have_no_unknown_blocks() {
        let dir = tempfile::tempdir().expect("造得出临时目录");
        init_at(dir.path(), None).expect("建得出");
        let project = crate::project::Project::load(dir.path()).expect("这是个项目");
        let pages = Site::collect(&project.pages_dir(), &project.config.index).expect("扫得动");
        assert!(!pages.pages().is_empty(), "骨架里至少该有一页");

        let templates =
            crate::render::context::template_pages(&project.templates_dir()).expect("读得动");
        let mut parser = orionml::Parser::new();
        parser.layer_templates(templates);
        for page in pages.pages() {
            let source = std::fs::read_to_string(&page.source).expect("读得动");
            let tree = parser.parse(&source);
            let context = orionml::render::RenderContext::new().with_parser(parser.clone());
            let rendered = orionml::render::render_with(&tree, &context);
            assert_eq!(
                rendered.problems.unknown + rendered.problems.misused,
                0,
                "{} 里有未知块或误用：\n{}",
                page.key,
                rendered.html
            );
        }
    }

    /// The site name lands in two places: `oriondocs.toml` and the home page title.
    #[test]
    fn the_site_name_lands_in_the_config_and_the_home_page() {
        let dir = tempfile::tempdir().expect("造得出临时目录");
        init_at(dir.path(), Some("桥梁笔记")).expect("建得出");

        assert_eq!(
            Config::load(dir.path()).expect("读得动").site_name,
            "桥梁笔记"
        );
        let home = std::fs::read_to_string(dir.path().join("pages/index.orionml")).expect("读得动");
        assert!(home.starts_with("# 桥梁笔记"), "{home}");
    }

    /// Without a name, the directory name is used — consistent with the mkdocs
    /// convention.
    #[test]
    fn without_a_name_the_directory_names_the_site() {
        let dir = tempfile::tempdir().expect("造得出临时目录");
        let root = dir.path().join("桥梁笔记");
        init_at(&root, None).expect("建得出");
        assert_eq!(Config::load(&root).expect("读得动").site_name, "桥梁笔记");
    }

    /// Quotes in the name must not make the config file unparsable — site names are
    /// written by humans.
    #[test]
    fn a_quoted_site_name_still_yields_a_parsable_config() {
        let dir = tempfile::tempdir().expect("造得出临时目录");
        init_at(dir.path(), Some(r#"甲"乙"#)).expect("建得出");
        assert_eq!(
            Config::load(dir.path()).expect("读得动").site_name,
            r#"甲"乙"#
        );
    }

    /// **All** placeholders in the skeleton are replaced — miss one and the user's
    /// project is left with a `{{site_name}}`. Pins down "only those two places in
    /// the skeleton use it".
    #[test]
    fn no_placeholder_survives_the_copy() {
        let dir = tempfile::tempdir().expect("造得出临时目录");
        init_at(dir.path(), Some("某站")).expect("建得出");

        for path in [
            "oriondocs.toml",
            "pages/index.orionml",
            "templates/example.orionml",
        ] {
            let text = std::fs::read_to_string(dir.path().join(path)).expect("读得动");
            assert!(
                !text.contains(SITE_NAME_TOKEN),
                "{path} 里还留着 {SITE_NAME_TOKEN}"
            );
        }
    }

    /// `{{body}}` in a template page is **not** a site name — it is a block
    /// placeholder filled in during rendering. If init replaced it too, that page
    /// would be ruined.
    #[test]
    fn the_template_pages_keep_their_own_placeholders() {
        let dir = tempfile::tempdir().expect("造得出临时目录");
        init_at(dir.path(), Some("某站")).expect("建得出");
        let template =
            std::fs::read_to_string(dir.path().join("templates/example.orionml")).expect("读得动");
        assert!(template.contains("{{body}}"), "{template}");
        assert!(!template.contains(SITE_NAME_TOKEN), "{template}");
    }

    /// **Only works in an empty directory** — this is the sole precondition of this
    /// command.
    #[test]
    fn a_directory_with_anything_in_it_is_refused() {
        let dir = tempfile::tempdir().expect("造得出临时目录");
        std::fs::write(dir.path().join("作者写的.md"), "别动我").expect("写得下");

        let message = init_at(dir.path(), None).unwrap_err();
        assert!(message.contains("已经有东西了"), "{message}");
        assert!(
            std::fs::read_to_string(dir.path().join("作者写的.md")).expect("读得动") == "别动我",
            "它不该被动过"
        );
    }

    /// Hidden files also count as "something" — a stray `.DS_Store` or the like
    /// should not be treated as an empty directory.
    #[test]
    fn a_hidden_file_also_counts_as_content() {
        let dir = tempfile::tempdir().expect("造得出临时目录");
        std::fs::write(dir.path().join(".gitkeep"), "").expect("写得下");
        assert!(
            init_at(dir.path(), None)
                .unwrap_err()
                .contains("已经有东西了")
        );
    }

    /// Running it twice must stop — not overwrite the home page the user has
    /// already written.
    #[test]
    fn running_init_twice_refuses() {
        let dir = tempfile::tempdir().expect("造得出临时目录");
        init_at(dir.path(), None).expect("第一次建得出");
        let message = init_at(dir.path(), None).unwrap_err();
        assert!(message.contains("已经有东西了"), "{message}");
    }

    /// Create the directory if it does not exist — `oriondocs init new-site` is the
    /// most common invocation.
    #[test]
    fn a_missing_directory_is_created() {
        let dir = tempfile::tempdir().expect("造得出临时目录");
        let fresh = dir.path().join("新站点");
        init_at(&fresh, None).expect("建得出");
        assert!(fresh.join("oriondocs.toml").is_file());
    }

    /// Would a slash in the site name corrupt the config's `site_name`? No (it is
    /// escaped), but the path-related parts are directories — this test just checks
    /// that the config reads back.
    #[test]
    fn the_copied_config_is_readable() {
        let dir = tempfile::tempdir().expect("造得出临时目录");
        init_at(dir.path(), None).expect("建得出");
        let config = Config::load(dir.path()).expect("读得动");
        assert_eq!(config.build_dir, PathBuf::from("build"));
    }
}
