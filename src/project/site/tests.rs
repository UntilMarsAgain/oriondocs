use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use orionml::render::{LinkResolver, ResolvedLink};

use super::paths::is_template_target;
use super::*;

fn temp_pages(files: &[&str]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("造得出临时目录");
    for file in files {
        let path = dir.path().join(file);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("建得出目录");
        }
        std::fs::write(&path, "# 页").expect("写得下");
    }
    dir
}

fn site_of(files: &[&str]) -> (tempfile::TempDir, Site) {
    site_with_home(files, "index")
}

fn site_with_home(files: &[&str], home: &str) -> (tempfile::TempDir, Site) {
    let dir = temp_pages(files);
    let site = Site::collect(dir.path(), home).expect("扫得动");
    (dir, site)
}

/// Page keys eventually become paths in the output: `.` / `..` / backslashes / control
/// characters are all rejected
#[test]
fn page_keys_refuse_path_segments_that_can_escape() {
    for key in [
        "",
        "..",
        "../x",
        "a/../b",
        "a//b",
        "/x",
        "a\\b",
        "a\u{0}b",
        "CON",
        "nul.txt",
        "指南/..",
    ] {
        assert!(check_key(key).is_err(), "{key:?} 该被拒绝");
    }
    for key in ["index", "指南/入门", "2.0", "我的 页", "com10", "auxiliary"] {
        assert!(check_key(key).is_ok(), "{key:?} 该通过");
    }
}

/// Even if upstream skips validation, assembling the output path must never keep `..`
#[test]
fn output_of_never_keeps_parent_segments() {
    assert_eq!(
        output_of("../pwn", "index"),
        PathBuf::from("pwn/index.html")
    );
    assert_eq!(
        output_of("a/../../b", "index"),
        PathBuf::from("a/b/index.html")
    );
    assert_eq!(output_of("index", "index"), PathBuf::from("index.html"));
}

/// A generated page's (TOC page's) key also comes from config and must not escape the site
/// directory either
#[test]
fn a_generated_page_key_cannot_escape() {
    let (_dir, mut site) = site_of(&["index.orionml"]);
    let page = Page {
        source: PathBuf::new(),
        key: "../pwn".to_string(),
        output: output_of("../pwn", "index"),
    };
    let error = site.insert(page).expect_err("该拒绝");
    assert!(error.contains("不是页名"), "{error}");
}

/// On Unix a backslash is a legal filename character; it must not be interpreted as a directory
/// separator
#[cfg(unix)]
#[test]
fn a_backslash_in_a_page_name_cannot_escape_the_site_dir() {
    let dir = temp_pages(&["index.orionml", "a\\..\\..\\pwn.orionml"]);
    let error = Site::collect(dir.path(), "index").expect_err("该拒绝");
    assert!(
        error.contains("不是页名") || error.contains("反斜杠"),
        "{error}"
    );
}

/// Symlinks are not followed: where a link points is its own business, and the site should not
/// pull outside content in on its behalf
#[cfg(unix)]
#[test]
fn a_symlinked_page_is_not_followed() {
    let dir = temp_pages(&["index.orionml", "real.orionml"]);
    std::os::unix::fs::symlink(
        dir.path().join("real.orionml"),
        dir.path().join("link.orionml"),
    )
    .expect("建得出符号链接");
    let site = Site::collect(dir.path(), "index").expect("扫得动");
    let keys: Vec<&str> = site.pages().iter().map(|page| page.key.as_str()).collect();
    assert_eq!(keys, vec!["index", "real"]);
    assert!(
        site.others().iter().any(|one| one == "link.orionml"),
        "{:?}",
        site.others()
    );
}

/// Keys have suffixes stripped and use `/`; output is always `<key>/index.html`
#[test]
fn pages_become_keys_and_index_files() {
    let (_dir, site) = site_of(&["index.orionml", "指南/入门.orionml", "手册.orionml"]);
    let keys: Vec<&str> = site.pages().iter().map(|page| page.key.as_str()).collect();
    assert_eq!(keys, vec!["index", "手册", "指南/入门"]);

    assert_eq!(
        site.by_key("指南/入门").map(|page| page.output.clone()),
        Some(PathBuf::from("指南/入门/index.html"))
    );
    assert_eq!(
        site.by_key("index").map(|page| page.output.clone()),
        Some(PathBuf::from("index.html"))
    );
}

/// A page's **URL** is directory-style, and the home page sits at the site root (with no level of
/// its own)
#[test]
fn a_pages_url_is_the_directory_it_was_written_to() {
    let (_dir, site) = site_of(&["index.orionml", "指南/入门.orionml", "我的 页.orionml"]);
    assert_eq!(site.by_key("index").expect("有首页").url_path("index"), "");
    assert_eq!(
        site.by_key("指南/入门")
            .expect("有那一页")
            .url_path("index"),
        "指南/入门/"
    );
    // Awkward characters in the key are encoded; Chinese characters are left as-is
    assert_eq!(
        site.by_key("我的 页").expect("有那一页").url_path("index"),
        "我的%20页/"
    );
}

/// Home is designated by `index` in `oriondocs.toml`: it can have any name and be nested, but
/// it lands at the site root, and other pages compute relative URLs from its key.
#[test]
fn a_configured_home_can_be_any_page() {
    let (_dir, site) = site_with_home(&["指南/首页.orionml", "指南/入门.orionml"], "指南/首页");
    assert_eq!(site.home(), "指南/首页");
    assert_eq!(
        site.by_key("指南/首页").map(|page| page.output.clone()),
        Some(PathBuf::from("index.html"))
    );
    assert_eq!(
        site.by_key("指南/入门").map(|page| page.output.clone()),
        Some(PathBuf::from("指南/入门/index.html"))
    );
    assert_eq!(
        site.by_key("指南/首页")
            .expect("有首页")
            .url_path("指南/首页"),
        ""
    );
    assert_eq!(site.href("指南/入门", "指南/首页"), "../../");
    assert_eq!(site.assets_href("指南/首页"), "assets");
}

/// When `index` points to a nonexistent page, the scan phase must clearly say which page was not
/// found.
#[test]
fn a_missing_home_page_is_reported() {
    let dir = temp_pages(&["index.orionml", "指南/入门.orionml"]);
    let error = Site::collect(dir.path(), "指南/首页").expect_err("该拒绝");
    assert!(error.contains("index"), "{error}");
    assert!(error.contains("指南/首页"), "{error}");
}

/// Only `.orionml` is recognized — `.md` is not a page
#[test]
fn plain_markdown_is_not_a_page() {
    let dir = temp_pages(&["甲.md"]);
    let error = Site::collect(dir.path(), "甲").expect_err("没有 .orionml 页面");
    assert!(error.contains("index") || error.contains("甲"), "{error}");
}

/// Files with the wrong suffix are not pages, and hidden directories are not collected either
#[test]
fn other_files_and_hidden_directories_are_skipped() {
    let (_dir, site) = site_with_home(
        &[
            "甲.orionml",
            "笔记.md",
            "笔记.txt",
            "没有后缀",
            ".git/config",
            ".草稿/被藏起来.orionml",
        ],
        "甲",
    );
    let keys: Vec<&str> = site.pages().iter().map(|page| page.key.as_str()).collect();
    assert_eq!(keys, vec!["甲"]);
}

/// Same-named files that are not `.orionml` do not compete for the page
#[test]
fn only_orionml_files_become_pages() {
    let (_dir, site) = site_with_home(&["甲.orionml"], "甲");
    assert_eq!(site.pages().len(), 1);
    assert!(site.duplicates().is_empty());
}

/// All the ways people write a target by hand resolve to the same page
#[test]
fn targets_are_matched_loosely() {
    for target in [
        "指南/入门",
        "./指南/入门",
        "指南\\入门",
        "指南/入门.orionml",
    ] {
        assert_eq!(normalize(target).as_deref(), Some("指南/入门"), "{target}");
    }
    // A bare filename stays a filename after normalization — which page it lands on is governed by
    // the "unique across the site" rule
    assert_eq!(normalize(" 入门 ").as_deref(), Some("入门"));
    assert_eq!(normalize("入门.md").as_deref(), Some("入门.md"));
    assert_eq!(normalize("A/B.ORIONML").as_deref(), Some("a/b"));
    assert_eq!(normalize(""), None);
    assert_eq!(normalize("   "), None);
}

/// Only the `template:` prefix is recognized, ignoring case and whitespace. Too loose, and a
/// **real red link** like `help:getting-started` would be skipped as a template page, leaving the report one
/// entry short; too strict, and `Template: card` would be falsely reported as missing
#[test]
fn template_targets_are_not_site_pages() {
    assert!(is_template_target("template:卡片"));
    assert!(is_template_target("Template: 卡片"));
    assert!(!is_template_target("卡片"));
    assert!(!is_template_target("帮助:入门"));
}

/// The asset prefix must count levels correctly — one `../` short, and the browser treats the
/// 404 stylesheet as empty, so the page renders naked, **with no error**
#[test]
fn the_asset_prefix_counts_the_depth_of_the_page() {
    assert_eq!(assets_href("index", "index"), "assets");
    assert_eq!(assets_href("示例", "index"), "../assets");
    assert_eq!(assets_href("指南/安装", "index"), "../../assets");
    assert_eq!(assets_href("指南/深入/安装", "index"), "../../../assets");
}

/// Pages are relative to each other, with one `../` per level walked up, and targets always end
/// in `/`
#[test]
fn hrefs_are_relative_and_end_with_a_slash() {
    assert_eq!(href("index", "指南/入门", "index"), "指南/入门/");
    assert_eq!(href("指南/入门", "手册", "index"), "../../手册/");
    assert_eq!(
        href("指南/深入/安装", "手册/入门", "index"),
        "../../../手册/入门/"
    );
}

/// How many **levels** to walk up to home: a page at `/guide/deep/install/` walks up three, equal to
/// the number of key segments
#[test]
fn the_home_link_walks_up_the_right_number_of_levels() {
    assert_eq!(href("index", "index", "index"), "./");
    assert_eq!(href("示例", "index", "index"), "../");
    assert_eq!(href("指南/入门", "index", "index"), "../../");
    assert_eq!(href("指南/深入/安装", "index", "index"), "../../../");
}

/// Links from deep pages must really point at the target page — one level short lands on
/// `/guide/manual/` instead of `/manual/`
#[test]
fn a_link_from_a_deep_page_lands_on_the_right_page() {
    assert_eq!(href("指南/入门", "手册", "index"), "../../手册/");
    assert_eq!(
        href("指南/深入/安装", "指南/入门", "index"),
        "../../../指南/入门/"
    );
    assert_eq!(href("指南/深入/安装", "index", "index"), "../../../");
}

/// Spaces and `#` in keys are percent-encoded; Chinese characters are left as-is
#[test]
fn hrefs_are_percent_encoded() {
    assert_eq!(href("index", "我的 页", "index"), "我的%20页/");
    assert_eq!(href("index", "a#b", "index"), "a%23b/");
}

/// The resolver: recognized targets get a URL, unrecognized ones record a red link
#[test]
fn the_resolver_links_inside_the_site_and_reports_the_rest() {
    let (_dir, site) = site_of(&["index.orionml", "指南/入门.orionml", "手册/安装.orionml"]);
    let site = Arc::new(site);
    let missing = Arc::new(Mutex::new(Vec::new()));

    let index = site.by_key("index").expect("有首页").clone();
    let home = Links::for_page(site.clone(), &index, missing.clone());
    let html = home.resolve("指南/入门").expect("认得出");
    let ResolvedLink::Link { url, .. } = html else {
        panic!("该给一个地址");
    };
    assert_eq!(url, "指南/入门/");
    assert!(home.resolve("没有这一页").is_none());
    assert!(missing.lock().expect("锁得住").len() == 1);

    let deep = site.by_key("指南/入门").expect("有那一页").clone();
    let inside = Links::for_page(site, &deep, missing.clone());
    let ResolvedLink::Link { url, .. } = inside.resolve("手册/安装").expect("认得出") else {
        panic!("该给一个地址");
    };
    assert_eq!(url, "../../手册/安装/");
}

/// Bare filenames like `[[getting-started]]`: recognized when unique across the site, **not guessed** when
/// there are several
#[test]
fn a_bare_file_name_works_only_when_it_is_unambiguous() {
    let (_dir, site) = site_of(&["index.orionml", "指南/入门.orionml", "手册/入门.orionml"]);
    let site = Arc::new(site);
    let missing = Arc::new(Mutex::new(Vec::new()));

    let home = Page {
        source: PathBuf::from("index.orionml"),
        key: "index".to_string(),
        output: output_of("index", "index"),
    };
    let links = Links::for_page(site, &home, missing.clone());
    assert!(links.resolve("入门").is_none(), "重名时不该替作者挑一个");

    let report = missing.lock().expect("锁得住").clone();
    assert_eq!(report.len(), 1);
    assert!(report[0].why.contains("好几页"), "{report:?}");
    assert!(report[0].why.contains("手册/入门"), "{report:?}");
}

/// A bare filename must resolve to the **only** page with that name
#[test]
fn a_bare_file_name_finds_the_only_page_with_that_name() {
    let (_dir, site) = site_of(&["index.orionml", "指南/入门.orionml"]);
    let site = Arc::new(site);
    let missing = Arc::new(Mutex::new(Vec::new()));
    let page = site.by_key("index").expect("有首页").clone();

    let ResolvedLink::Link { url, attributes } = Links::for_page(site, &page, missing.clone())
        .resolve("入门")
        .expect("认得出")
    else {
        panic!("该给一个地址");
    };
    assert_eq!(url, "指南/入门/");
    assert_eq!(
        attributes,
        vec![("data-orionml-page".to_string(), "指南/入门".to_string())]
    );
}

/// Template pages are not site pages — treated as red links, but **not reported**
#[test]
fn template_targets_stay_out_of_the_report() {
    let (_dir, site) = site_of(&["index.orionml"]);
    let site = Arc::new(site);
    let missing = Arc::new(Mutex::new(Vec::new()));
    let page = site.pages()[0].clone();
    let links = Links::for_page(site, &page, missing.clone());

    assert!(links.resolve("template:卡片").is_none());
    assert!(missing.lock().expect("锁得住").is_empty());
}

/// The same target written twice on one page is reported only once — if the report is full of
/// duplicate rows, the real misses become invisible
#[test]
fn the_same_target_twice_is_reported_once() {
    let (_dir, site) = site_of(&["index.orionml"]);
    let site = Arc::new(site);
    let missing = Arc::new(Mutex::new(Vec::new()));
    let page = site.pages()[0].clone();
    let links = Links::for_page(site, &page, missing.clone());

    links.resolve("没有这一页");
    links.resolve("没有这一页");
    assert_eq!(missing.lock().expect("锁得住").len(), 1);
}

/// `[interwiki]` links: `[[namespace:NAME]]` resolves to a URL template, gets the interwiki
/// class/data attribute and is not recorded as a red link
#[test]
fn interwiki_links_use_configured_namespaces() {
    let (_dir, site) = site_of(&["index.orionml"]);
    let site = Arc::new(site);
    let missing = Arc::new(Mutex::new(Vec::new()));
    let page = site.by_key("index").expect("有首页").clone();
    let interwiki = Arc::new(BTreeMap::from([
        (
            "wikipedia".to_string(),
            "https://en.wikipedia.org/wiki/$1".to_string(),
        ),
        ("docs".to_string(), "https://example.com/docs/".to_string()),
    ]));
    let links = Links::for_page(site, &page, missing.clone()).with_interwiki(interwiki);

    let ResolvedLink::Link { url, attributes } = links
        .resolve("Wikipedia:Rust language")
        .expect("跨站链接该认得出")
    else {
        panic!("该给一个链接");
    };
    assert_eq!(url, "https://en.wikipedia.org/wiki/Rust%20language");
    assert_eq!(
        attributes,
        vec![
            (
                "class".to_string(),
                "orionml-wikilink--interwiki".to_string()
            ),
            (
                "data-orionml-interwiki".to_string(),
                "wikipedia".to_string()
            ),
            ("rel".to_string(), "noopener".to_string()),
        ]
    );

    let ResolvedLink::Link { url, .. } = links
        .resolve("docs:guide/intro")
        .expect("没有 $1 时追加页面名")
    else {
        panic!("该给一个链接");
    };
    assert_eq!(url, "https://example.com/docs/guide/intro");

    let ResolvedLink::Link { url, .. } = links
        .resolve("wikipedia:Category:Rust")
        .expect("页面名里允许冒号")
    else {
        panic!("该给一个链接");
    };
    assert_eq!(url, "https://en.wikipedia.org/wiki/Category%3ARust");

    assert!(links.resolve("unknown:Rust").is_none());
    assert_eq!(missing.lock().expect("锁得住").len(), 1);
}
