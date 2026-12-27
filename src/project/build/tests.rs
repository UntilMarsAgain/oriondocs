use super::*;

use crate::cli::options::{Build, Init};
use crate::project::config::{NavEntry, NavNode};
use crate::project::site::{Site, output_of};

use super::clean::staging_dir;
use super::nav::{ResolvedNav, nav_for, resolve_nav, toc_body};
use std::collections::BTreeMap;

/// The most commonly built leaf entry in tests.
fn leaf(label: &str, target: &str) -> ResolvedNav {
    ResolvedNav {
        label: label.to_string(),
        target: Some(target.to_string()),
        overview: None,
        children: Vec::new(),
    }
}

/// The temporary directory name does not follow the output directory name: `build_dir` may be non-ASCII, but the temp name uses only ASCII
#[test]
fn the_staging_name_is_ascii_even_for_a_non_ascii_build_dir() {
    let dir = tempfile::tempdir().expect("造得出临时目录");
    let staging = staging_dir(&dir.path().join("构建")).expect("算得出");
    let name = staging
        .file_name()
        .expect("有名字")
        .to_string_lossy()
        .into_owned();
    assert!(name.starts_with(".oriondocs-tmp-"), "{name}");
    assert!(name.is_ascii(), "{name}");
}

/// A small site: an index plus two pages, a guide/entry page and a manual page
fn site_of(files: &[&str]) -> (tempfile::TempDir, Site) {
    let dir = tempfile::tempdir().expect("造得出临时目录");
    for file in files {
        let path = dir.path().join(file);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("建得出目录");
        }
        std::fs::write(&path, "# 页").expect("写得下");
    }
    let site = Site::collect(dir.path(), "index").expect("扫得动");
    (dir, site)
}

/// A generated table-of-contents page: after `insert`, both navigation and in-site links can reach it
#[test]
fn an_inserted_page_lands_in_the_site() {
    let (_dir, mut site) = site_of(&["index.orionml", "指南/入门.orionml"]);
    site.insert(Page {
        source: PathBuf::new(),
        key: "目录".to_string(),
        output: output_of("目录", "index"),
    })
    .expect("插得进");
    assert!(site.by_key("目录").is_some(), "{:?}", site.pages());
    assert_eq!(site.pages().len(), 3);

    // Colliding with an existing key is an error — the generated page must not silently overwrite an author-written page
    let mut again = site.clone();
    let error = again
        .insert(Page {
            source: PathBuf::new(),
            key: "目录".to_string(),
            output: output_of("目录", "index"),
        })
        .expect_err("重复键该报错");
    assert!(error.contains("目录"), "{error}");
}

/// Navigation resolution: strings follow the `[[name]]` rules, single-entry maps resolve by key, and the TOC button is appended automatically at the end
#[test]
fn nav_resolves_against_the_site_and_appends_the_toc_button() {
    let (_dir, site) = site_of(&["index.orionml", "指南/入门.orionml", "手册.orionml"]);
    let resolved = resolve_nav(
        &[
            NavEntry::SameName("手册".to_string()),
            NavEntry::Named(BTreeMap::from([(
                "指南".to_string(),
                "指南/入门".to_string(),
            )])),
        ],
        "目录",
        &site,
    )
    .expect("都指得到");
    assert_eq!(
        resolved,
        vec![
            leaf("手册", "手册"),
            leaf("指南", "指南/入门"),
            // Automatically appended TOC button
            leaf("目录", "目录"),
        ]
    );

    // If the author already points to the TOC page, do not append it again — two buttons would be redundant
    let mut site = site;
    site.insert(Page {
        source: PathBuf::new(),
        key: "目录".to_string(),
        output: output_of("目录", "index"),
    })
    .expect("插得进");
    let resolved = resolve_nav(
        &[NavEntry::Named(BTreeMap::from([(
            "全部页面".to_string(),
            "目录".to_string(),
        )]))],
        "目录",
        &site,
    )
    .expect("指得到");
    assert_eq!(resolved.len(), 1, "{resolved:?}");

    // Anything unresolvable is an error, and the error includes that entry
    let error =
        resolve_nav(&[NavEntry::SameName("没有这页".to_string())], "", &site).expect_err("该报错");
    assert!(error.contains("没有这页"), "{error}");
    let error = resolve_nav(
        &[NavEntry::Named(BTreeMap::from([(
            "别名".to_string(),
            "指南/不存在".to_string(),
        )]))],
        "",
        &site,
    )
    .expect_err("该报错");
    assert!(error.contains("指南/不存在"), "{error}");
}

/// Navigation for a single page: hrefs are relative to that page, and the current page only adds `aria-current`
#[test]
fn nav_for_marks_the_current_page_and_uses_relative_hrefs() {
    let list = vec![leaf("首页", "index"), leaf("手册", "手册")];
    let on_manual = nav_for(&list, "手册", "index");
    assert_eq!(on_manual.len(), 2);
    // Manual → index: go up one level to the root
    assert_eq!(on_manual[0].href, "../");
    assert!(!on_manual[0].active);
    // Manual → manual: go up one level then enter the directory — links between pages are always relative
    assert_eq!(on_manual[1].href, "../手册/");
    assert!(on_manual[1].active);

    let on_index = nav_for(&list, "index", "index");
    // Index → index: the href is the current directory itself
    assert_eq!(on_index[0].href, "./");
    assert!(on_index[0].active);
    // Index → manual: enter the directory directly
    assert_eq!(on_index[1].href, "手册/");
    assert!(!on_index[1].active);
}

/// Nested navigation: a parent with both page and children gets an automatic "Overview", and multi-level menus follow the tree
#[test]
fn nav_resolves_nested_menus_and_supplies_the_overview() {
    let (_dir, site) = site_of(&[
        "index.orionml",
        "指南/入门.orionml",
        "指南/安装.orionml",
        "指南/插件.orionml",
        "目录.orionml",
    ]);
    let resolved = resolve_nav(
        &[NavEntry::Node(NavNode {
            label: "指南".to_string(),
            page: Some("指南/入门".to_string()),
            overview: Some("总览".to_string()),
            children: vec![
                NavEntry::Node(NavNode {
                    label: "安装".to_string(),
                    page: Some("指南/安装".to_string()),
                    overview: None,
                    children: Vec::new(),
                }),
                NavEntry::Node(NavNode {
                    label: "进阶".to_string(),
                    page: None,
                    overview: None,
                    children: vec![NavEntry::Node(NavNode {
                        label: "插件".to_string(),
                        page: Some("指南/插件".to_string()),
                        overview: None,
                        children: Vec::new(),
                    })],
                }),
            ],
        })],
        "目录",
        &site,
    )
    .expect("都指得到");
    assert_eq!(resolved[0].label, "指南");
    assert_eq!(resolved[0].target.as_deref(), Some("指南/入门"));
    assert_eq!(resolved[0].overview.as_deref(), Some("总览"));
    assert_eq!(resolved[0].children.len(), 2);
    assert_eq!(resolved[0].children[1].children[0].label, "插件");
    // The TOC page is not in the config, so it is appended at the end of the top level
    assert_eq!(resolved.last().unwrap().label, "目录");

    let on_intro = nav_for(&resolved, "指南/入门", "index");
    let guide = &on_intro[0];
    assert_eq!(guide.href, "", "父项是菜单标题，不落链接");
    assert!(!guide.active);
    assert_eq!(guide.children[0].label, "总览");
    assert!(guide.children[0].active, "当前页在「概述」子项上");
    assert_eq!(guide.children[0].href, "../../指南/入门/");
    assert_eq!(guide.children[1].href, "../../指南/安装/");
    assert_eq!(guide.children[2].children[0].href, "../../指南/插件/");
}

/// When the TOC page is already nested in a submenu, do not add a duplicate entry at the top level
#[test]
fn nav_finds_the_toc_page_at_any_depth() {
    let (_dir, site) = site_of(&["index.orionml", "目录.orionml"]);
    let resolved = resolve_nav(
        &[NavEntry::Node(NavNode {
            label: "更多".to_string(),
            page: None,
            overview: None,
            children: vec![leaf_entry("全部页面", "目录")],
        })],
        "目录",
        &site,
    )
    .expect("指得到");
    assert_eq!(resolved.len(), 1);
    assert_eq!(resolved[0].children[0].target.as_deref(), Some("目录"));
}

fn leaf_entry(label: &str, target: &str) -> NavEntry {
    NavEntry::Node(NavNode {
        label: label.to_string(),
        page: Some(target.to_string()),
        overview: None,
        children: Vec::new(),
    })
}

/// The TOC page body: one link per page, with the index showing the site name
#[test]
fn the_toc_body_lists_every_page() {
    let (_dir, site) = site_of(&["index.orionml", "指南/入门.orionml"]);
    let body = toc_body(&site, "桥梁笔记", "目录");
    assert!(body.contains("<ul class=\"orionml-toc-page\">"), "{body}");
    assert!(body.contains(">桥梁笔记<"), "首页该显示站点名：{body}");
    assert!(body.contains(">入门<"), "{body}");
    assert!(body.contains("指南/入门"), "键该陪着链接显示：{body}");
    // Links are relative to the TOC page: it lives under the site's TOC output directory, so returning to the index goes up one level
    assert!(body.contains(r#"href="../""#), "{body}");
    assert!(body.contains(r#"href="../指南/入门/""#), "{body}");
}

/// A temporary site per project: the skeleton created by `init` is already buildable
fn scaffold() -> (tempfile::TempDir, Project) {
    let dir = tempfile::tempdir().expect("造得出临时目录");
    let root = dir.path().join("站点");
    crate::project::init::run(&Init {
        dir: Some(root.clone()),
        name: Some("测试站点".to_string()),
    })
    .expect("建得出");
    (dir, Project::load(&root).expect("这是个项目"))
}

fn build_options() -> Build {
    Build {
        clean: false,
        strict: false,
        builtin: false,
        external_script: String::from("cdn"),
        jobs: 0,
        allow_outside: false,
    }
}

/// End to end: a built page carries its sidebar TOC, while a page with only an h1 has no empty TOC.
/// Links in the TOC are `#anchor` links; they do not go through the site root, so `site_url` / asset prefixes cannot affect them.
#[test]
fn a_built_page_carries_its_sidebar_and_a_plain_page_has_none() {
    let (_dir, project) = scaffold();
    std::fs::write(
        project.pages_dir().join("指南.orionml"),
        "# 指南\n\n## 安装\n\n### 细节\n",
    )
    .expect("写得下");
    std::fs::write(
        project.pages_dir().join("空白.orionml"),
        "# 空白\n\n只有一段正文。\n",
    )
    .expect("写得下");

    build_into(&project, &build_options(), &project.site_dir()).expect("出得来");

    let page = std::fs::read_to_string(project.site_dir().join("指南/index.html")).expect("读得动");
    assert!(
        page.contains(r#"<aside class="orionml-toc orionml-toc--wide">"#),
        "{page}"
    );
    assert!(page.contains(r##"href="#安装""##), "{page}");
    assert!(page.contains(r##"href="#细节""##), "{page}");
    assert!(
        page.contains(r#"<summary class="orionml-toc__summary">On this page</summary>"#),
        "{page}"
    );
    // The TOC comes before the body (its column is on the left on wide screens)
    assert!(
        page.find("orionml-toc").expect("有目录")
            < page
                .find(r#"<article class="orionml-content">"#)
                .expect("有正文"),
        "{page}"
    );

    let plain =
        std::fs::read_to_string(project.site_dir().join("空白/index.html")).expect("读得动");
    assert!(
        !plain.contains("orionml-toc"),
        "只有 h1 的页面不该有空目录：{plain}"
    );
}

/// Narrow-screen collapsing relies on CSS switching between two structures, not JS: the breakpoint, hiding the wide variant, and showing details must all be present
#[test]
fn the_stylesheet_collapses_the_sidebar_at_the_narrow_breakpoint() {
    let css = crate::render::page::default_site_css();
    let narrow = css
        .find("@media (max-width: 99.99rem)")
        .expect("窄屏断点该在");
    let narrow: String = css[narrow..].chars().take(900).collect();
    assert!(narrow.contains(".orionml-toc--wide {"), "{narrow}");
    assert!(narrow.contains("display: none;"), "{narrow}");
    assert!(narrow.contains(".orionml-toc--narrow {"), "{narrow}");
    assert!(narrow.contains("display: block;"), "{narrow}");
    assert!(narrow.contains(".orionml-toc__summary"), "{narrow}");

    // Do not print the TOC on paper
    let print = css.rfind("@media print").expect("打印规则该在");
    let print: String = css[print..].chars().take(300).collect();
    assert!(print.contains(".orionml-toc {"), "{print}");
    assert!(print.contains("display: none;"), "{print}");
}
