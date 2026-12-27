//! `oriondocs new` — create a new page under `pages/`.
//!
//! Page names may include subdirectories such as `guides/getting-started`; the
//! directories are created automatically — the site's top-level sections are just
//! directories in the filesystem (see [`crate::project::site`]), so there is no need
//! for a separate "which pages belong to which section" list.
//!
//! **Never overwrites**: if that page exists, the author wrote it; making it vanish
//! on request is a different matter (to delete it, use `rm` — visible and explicit).

use std::path::{Path, PathBuf};

use crate::cli::options::New;
use crate::project::{Project, shown, write_file};

use tracing::info;

/// The skeleton for a new page. `{{title}}` and `{{home}}` are replaced by [`create`].
const SKELETON: &str = "\
# {{title}}

这一页是 `oriondocs new` 建的，写点东西吧。
{{home}}";

pub fn run(options: &New) -> Result<(), String> {
    let project = Project::open()?;
    create(&project, options)
}

/// Already inside a project; create a page.
///
/// Separated from [`run`] so it can be tested directly: **changing the process's
/// current directory in tests is a concurrency risk**, and everything verified here
/// (page name validation, not overwriting, the back-to-home link) is independent of
/// "where the command was run from".
fn create(project: &Project, options: &New) -> Result<(), String> {
    let pages = project.pages_dir();
    if !pages.is_dir() {
        return Err(format!(
            "正文目录不在（{}）\n要么这个项目还没建好，要么 oriondocs.toml 里的 pages_dir 指错了",
            shown(&pages)
        ));
    }

    let key = check(&options.name)?;
    let path = pages.join(source_of(&key));
    let relative = path
        .strip_prefix(&project.root)
        .map_err(|_| format!("新页路径不在项目里：{}", shown(&path)))?;
    let path = project.contained(relative, "新页")?;

    let title = options
        .title
        .clone()
        .unwrap_or_else(|| key.rsplit('/').next().unwrap_or(&key).to_string());

    if path.exists() {
        return Err(format!("{} 已经在了", shown(&path)));
    }

    // The back-to-home link is added only when a home page **actually exists** —
    // pointing at a nonexistent page would be a broken link. The home page key comes
    // from `index` in oriondocs.toml, no longer hard-coded to the page named `index`.
    let home_key = crate::project::site::normalize(&project.config.index)
        .ok_or_else(|| "index 不能为空：它是首页的页键".to_string())?;
    let home = if has_home_page(&pages, &home_key) {
        format!("\n\n[[{home_key}|回首页]]")
    } else {
        String::new()
    };
    write_file(
        &path,
        &SKELETON
            .replace("{{title}}", &title)
            .replace("{{home}}", &home),
    )?;

    info!("建了 {}", shown(&path));
    info!("下一步：`oriondocs build`");
    Ok(())
}

/// Page name validation: first treat backslashes as separators per command-line
/// convention, then apply the same key validation as the site scanner.
///
/// Any page creatable here must be accepted by `Site::collect` — if each side wrote
/// its own validation, one side would eventually let something through that the other
/// rejects, and by then the file would already exist.
fn check(name: &str) -> Result<String, String> {
    let trimmed = name.trim().replace('\\', "/");
    crate::project::site::check_key(&trimmed).map_err(|why| format!("页名不能用：{why}"))?;
    Ok(trimmed)
}

/// Key → source file path: `<page name>.orionml`.
fn source_of(key: &str) -> PathBuf {
    source_with(key, ".orionml")
}

/// Key → source file path with the given suffix. The suffix is **appended**, not
/// set via `set_extension`: when the last segment of the page name contains a dot
/// (e.g. `2.0`), `set_extension` would clobber the `.0`.
fn source_with(key: &str, suffix: &str) -> PathBuf {
    let mut path = PathBuf::new();
    for segment in key.split('/') {
        path.push(segment);
    }
    path.as_mut_os_string().push(suffix);
    path
}

/// Whether the configured home page exists (only `.orionml` is recognized).
fn has_home_page(pages: &Path, key: &str) -> bool {
    [".orionml"]
        .iter()
        .any(|suffix| pages.join(source_with(key, suffix)).is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::options::Init;
    use crate::project::site::Site;

    /// A project with a freshly created skeleton, plus the project itself.
    fn scaffold() -> (tempfile::TempDir, Project) {
        let dir = tempfile::tempdir().expect("造得出临时目录");
        let root = dir.path().join("站点");
        crate::project::init::run(&Init {
            dir: Some(root.clone()),
            name: None,
        })
        .expect("建得出");
        let project = Project::load(&root).expect("这是个项目");
        (dir, project)
    }

    fn new(project: &Project, name: &str) -> Result<(), String> {
        create(
            project,
            &New {
                name: name.to_string(),
                title: None,
            },
        )
    }

    /// A new page must land in the right place and be discoverable again:
    /// `pages/guides/getting-started.orionml` is created and the site scan must find
    /// it — if it's off by a bit, the author creates a page that `build` can't find.
    #[test]
    fn a_new_page_lands_in_pages_and_gets_picked_up() {
        let (_dir, project) = scaffold();
        new(&project, "指南/入门").expect("建得出");

        let path = project.pages_dir().join("指南/入门.orionml");
        assert!(path.is_file(), "没建出 {}", path.display());
        let text = std::fs::read_to_string(&path).expect("读得动");
        assert!(text.starts_with("# 入门"), "{text}");

        let site = Site::collect(&project.pages_dir(), &project.config.index).expect("扫得动");
        assert!(site.by_key("指南/入门").is_some(), "{:?}", site.pages());
    }

    /// A dot in a page name is **part of the page name**, not a separator — both the
    /// filename and the key must keep it.
    ///
    /// With `set_extension`, `2.0` would become `2`: the file would overwrite another
    /// existing page and the key would change too.
    #[test]
    fn a_dotted_page_name_keeps_its_dot() {
        let (_dir, project) = scaffold();
        new(&project, "2.0").expect("建得出");

        let path = project.pages_dir().join("2.0.orionml");
        assert!(path.is_file(), "没建出 {}", path.display());

        // The key is still `2.0` — matching the site scanner (whose `strip_suffix`
        // only recognizes `.orionml`).
        let site = Site::collect(&project.pages_dir(), &project.config.index).expect("扫得动");
        assert!(site.by_key("2.0").is_some(), "{:?}", site.pages());
    }

    /// When the skeleton's home page exists, the "back to home" link should be
    /// there; it is an internal link, not a broken one.
    #[test]
    fn the_back_link_is_only_added_when_there_is_a_home_page() {
        let (_dir, project) = scaffold();
        new(&project, "甲").expect("建得出");
        let with_home =
            std::fs::read_to_string(project.pages_dir().join("甲.orionml")).expect("读得动");
        assert!(with_home.contains("[[index|回首页]]"), "{with_home}");

        std::fs::remove_file(project.pages_dir().join("index.orionml")).expect("删得掉");
        new(&project, "乙").expect("建得出");
        let without =
            std::fs::read_to_string(project.pages_dir().join("乙.orionml")).expect("读得动");
        assert!(!without.contains("回首页"), "没有首页就不该指它：{without}");
    }

    /// `--title` overrides the page name; the title and filename need not match.
    #[test]
    fn the_title_can_differ_from_the_file_name() {
        let (_dir, project) = scaffold();
        create(
            &project,
            &New {
                name: "about".to_string(),
                title: Some("关于".to_string()),
            },
        )
        .expect("建得出");

        let text =
            std::fs::read_to_string(project.pages_dir().join("about.orionml")).expect("读得动");
        assert!(text.starts_with("# 关于"), "{text}");
    }

    /// An existing page is not overwritten.
    #[test]
    fn an_existing_page_is_not_overwritten() {
        let (_dir, project) = scaffold();
        let path = project.pages_dir().join("index.orionml");
        std::fs::write(&path, "# 我写过了").expect("改得下");

        let message = new(&project, "index").unwrap_err();
        assert!(message.contains("index"), "{message}");
        assert_eq!(
            std::fs::read_to_string(&path).expect("读得动"),
            "# 我写过了"
        );
    }

    /// The page name is a relative path inside `pages/` and may not climb upward.
    #[test]
    fn a_page_name_may_not_climb_out_of_pages() {
        for name in [
            "../逃出",
            "指南/../../逃出",
            "",
            "   ",
            "指南//入门",
            "./入门",
        ] {
            assert!(check(name).is_err(), "{name:?} 不该被接受");
        }
        assert_eq!(check(" 指南/入门 ").unwrap(), "指南/入门");
        assert_eq!(check("入门").unwrap(), "入门");
    }

    /// Windows reserved names must be rejected here — by the time `Site::collect`
    /// reports them, the file would already have been created.
    #[test]
    fn a_reserved_page_name_is_refused_before_a_file_exists() {
        let (_dir, project) = scaffold();
        for name in ["CON", "指南/COM1", "NUL.txt"] {
            let message = new(&project, name).unwrap_err();
            assert!(message.contains("保留名"), "{name}: {message}");
            assert!(
                !project.pages_dir().join(name).exists(),
                "{name} 不该留下文件"
            );
        }
    }

    /// If `pages_dir` points to the wrong place, say which directory it was — include
    /// the path in the error so the author doesn't have to guess.
    #[test]
    fn a_missing_pages_directory_says_where_it_looked() {
        let dir = tempfile::tempdir().expect("造得出临时目录");
        std::fs::write(
            dir.path().join("oriondocs.toml"),
            "site_name = \"甲\"\npages_dir = \"根本没有这个\"\ntemplates_dir = \"templates\"\nbuild_dir = \"build\"\nindex = \"index\"\n",
        )
        .expect("写得下");
        let project = Project::load(dir.path()).expect("读得动");

        let message = new(&project, "甲").unwrap_err();
        assert!(message.contains("根本没有这个"), "{message}");
    }

    /// Argument parsing: the page name for `new` is required.
    #[test]
    fn new_parses_its_page_name() {
        use crate::cli::options::{Cli, Command};
        use clap::Parser;
        let cli = Cli::try_parse_from(["orionml", "new", "指南/入门"]).expect("该行");
        assert!(matches!(
            cli.command,
            Command::New(New {
                name,
                title: None,
                ..
            }) if name == "指南/入门"
        ));
    }
}
