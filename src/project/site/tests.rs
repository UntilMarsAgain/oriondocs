use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use orionml::render::{LinkResolver, ResolvedLink};

use super::paths::is_template_target;
use super::*;

fn temp_pages(files: &[&str]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("create temp dir");
    for file in files {
        let path = dir.path().join(file);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create directory");
        }
        std::fs::write(&path, "# page").expect("write file");
    }
    dir
}

fn site_of(files: &[&str]) -> (tempfile::TempDir, Site) {
    site_with_home(files, "index")
}

fn site_with_home(files: &[&str], home: &str) -> (tempfile::TempDir, Site) {
    let dir = temp_pages(files);
    let site = Site::collect(dir.path(), home).expect("scan site");
    (dir, site)
}

/// Page keys eventually become paths in the output: `.` / `..` / backslashes / control
/// characters are all rejected
#[test]
fn page_keys_refuse_path_segments_that_can_escape() {
    for key in [
        "", "..", "../x", "a/../b", "a//b", "/x", "a\\b", "a\u{0}b", "CON", "nul.txt", "guide/..",
    ] {
        assert!(check_key(key).is_err(), "{key:?} should be rejected");
    }
    for key in [
        "index",
        "guide/getting-started",
        "2.0",
        "my page",
        "com10",
        "auxiliary",
    ] {
        assert!(check_key(key).is_ok(), "{key:?} should pass");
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
    let error = site.insert(page).expect_err("should reject");
    assert!(error.contains("not a page name"), "{error}");
}

/// On Unix a backslash is a legal filename character; it must not be interpreted as a directory
/// separator
#[cfg(unix)]
#[test]
fn a_backslash_in_a_page_name_cannot_escape_the_site_dir() {
    let dir = temp_pages(&["index.orionml", "a\\..\\..\\pwn.orionml"]);
    let error = Site::collect(dir.path(), "index").expect_err("should reject");
    assert!(
        error.contains("not a page name") || error.contains("backslash"),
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
    .expect("create symlink");
    let site = Site::collect(dir.path(), "index").expect("scan site");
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
    let (_dir, site) = site_of(&[
        "index.orionml",
        "guide/getting-started.orionml",
        "manual.orionml",
    ]);
    let keys: Vec<&str> = site.pages().iter().map(|page| page.key.as_str()).collect();
    assert_eq!(keys, vec!["guide/getting-started", "index", "manual"]);

    assert_eq!(
        site.by_key("guide/getting-started")
            .map(|page| page.output.clone()),
        Some(PathBuf::from("guide/getting-started/index.html"))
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
    let (_dir, site) = site_of(&[
        "index.orionml",
        "guide/getting-started.orionml",
        "my page.orionml",
        "café.orionml",
    ]);
    assert_eq!(
        site.by_key("index")
            .expect("has home page")
            .url_path("index"),
        ""
    );
    assert_eq!(
        site.by_key("guide/getting-started")
            .expect("has that page")
            .url_path("index"),
        "guide/getting-started/"
    );
    // Awkward characters in the key are encoded; non-ASCII characters are left as-is
    assert_eq!(
        site.by_key("my page")
            .expect("has that page")
            .url_path("index"),
        "my%20page/"
    );
    assert_eq!(
        site.by_key("café")
            .expect("has that page")
            .url_path("index"),
        "café/"
    );
}

/// Home is designated by `index` in `oriondocs.toml`: it can have any name and be nested, but
/// it lands at the site root, and other pages compute relative URLs from its key.
#[test]
fn a_configured_home_can_be_any_page() {
    let (_dir, site) = site_with_home(
        &["guide/home.orionml", "guide/getting-started.orionml"],
        "guide/home",
    );
    assert_eq!(site.home(), "guide/home");
    assert_eq!(
        site.by_key("guide/home").map(|page| page.output.clone()),
        Some(PathBuf::from("index.html"))
    );
    assert_eq!(
        site.by_key("guide/getting-started")
            .map(|page| page.output.clone()),
        Some(PathBuf::from("guide/getting-started/index.html"))
    );
    assert_eq!(
        site.by_key("guide/home")
            .expect("has home page")
            .url_path("guide/home"),
        ""
    );
    assert_eq!(site.href("guide/getting-started", "guide/home"), "../../");
    assert_eq!(site.assets_href("guide/home"), "assets");
}

/// When `index` points to a nonexistent page, the scan phase must clearly say which page was not
/// found.
#[test]
fn a_missing_home_page_is_reported() {
    let dir = temp_pages(&["index.orionml", "guide/getting-started.orionml"]);
    let error = Site::collect(dir.path(), "guide/home").expect_err("should reject");
    assert!(error.contains("index"), "{error}");
    assert!(error.contains("guide/home"), "{error}");
}

/// Only `.orionml` is recognized — `.md` is not a page
#[test]
fn plain_markdown_is_not_a_page() {
    let dir = temp_pages(&["a.md"]);
    let error = Site::collect(dir.path(), "a").expect_err("no .orionml page");
    assert!(error.contains("index") || error.contains("a"), "{error}");
}

/// Files with the wrong suffix are not pages, and hidden directories are not collected either
#[test]
fn other_files_and_hidden_directories_are_skipped() {
    let (_dir, site) = site_with_home(
        &[
            "a.orionml",
            "notes.md",
            "notes.txt",
            "no-extension",
            ".git/config",
            ".drafts/hidden.orionml",
        ],
        "a",
    );
    let keys: Vec<&str> = site.pages().iter().map(|page| page.key.as_str()).collect();
    assert_eq!(keys, vec!["a"]);
}

/// Same-named files that are not `.orionml` do not compete for the page
#[test]
fn only_orionml_files_become_pages() {
    let (_dir, site) = site_with_home(&["a.orionml"], "a");
    assert_eq!(site.pages().len(), 1);
    assert!(site.duplicates().is_empty());
}

/// All the ways people write a target by hand resolve to the same page
#[test]
fn targets_are_matched_loosely() {
    for target in [
        "guide/getting-started",
        "./guide/getting-started",
        "guide\\getting-started",
        "guide/getting-started.orionml",
    ] {
        assert_eq!(
            normalize(target).as_deref(),
            Some("guide/getting-started"),
            "{target}"
        );
    }
    // A bare filename stays a filename after normalization — which page it lands on is governed by
    // the "unique across the site" rule
    assert_eq!(
        normalize(" getting-started ").as_deref(),
        Some("getting-started")
    );
    assert_eq!(
        normalize("getting-started.md").as_deref(),
        Some("getting-started.md")
    );
    assert_eq!(normalize("A/B.ORIONML").as_deref(), Some("a/b"));
    assert_eq!(normalize(""), None);
    assert_eq!(normalize("   "), None);
}

/// Only the `template:` prefix is recognized, ignoring case and whitespace. Too loose, and a
/// **real red link** like `help:getting-started` would be skipped as a template page, leaving the report one
/// entry short; too strict, and `Template: card` would be falsely reported as missing
#[test]
fn template_targets_are_not_site_pages() {
    assert!(is_template_target("template:card"));
    assert!(is_template_target("Template: card"));
    assert!(!is_template_target("card"));
    assert!(!is_template_target("help:getting-started"));
}

/// The asset prefix must count levels correctly — one `../` short, and the browser treats the
/// 404 stylesheet as empty, so the page renders naked, **with no error**
#[test]
fn the_asset_prefix_counts_the_depth_of_the_page() {
    assert_eq!(assets_href("index", "index"), "assets");
    assert_eq!(assets_href("example", "index"), "../assets");
    assert_eq!(assets_href("guide/install", "index"), "../../assets");
    assert_eq!(
        assets_href("guide/deep/install", "index"),
        "../../../assets"
    );
}

/// Pages are relative to each other, with one `../` per level walked up, and targets always end
/// in `/`
#[test]
fn hrefs_are_relative_and_end_with_a_slash() {
    assert_eq!(
        href("index", "guide/getting-started", "index"),
        "guide/getting-started/"
    );
    assert_eq!(
        href("guide/getting-started", "manual", "index"),
        "../../manual/"
    );
    assert_eq!(
        href("guide/deep/install", "manual/getting-started", "index"),
        "../../../manual/getting-started/"
    );
}

/// How many **levels** to walk up to home: a page at `/guide/deep/install/` walks up three, equal to
/// the number of key segments
#[test]
fn the_home_link_walks_up_the_right_number_of_levels() {
    assert_eq!(href("index", "index", "index"), "./");
    assert_eq!(href("example", "index", "index"), "../");
    assert_eq!(href("guide/getting-started", "index", "index"), "../../");
    assert_eq!(href("guide/deep/install", "index", "index"), "../../../");
}

/// Links from deep pages must really point at the target page — one level short lands on
/// `/guide/manual/` instead of `/manual/`
#[test]
fn a_link_from_a_deep_page_lands_on_the_right_page() {
    assert_eq!(
        href("guide/getting-started", "manual", "index"),
        "../../manual/"
    );
    assert_eq!(
        href("guide/deep/install", "guide/getting-started", "index"),
        "../../../guide/getting-started/"
    );
    assert_eq!(href("guide/deep/install", "index", "index"), "../../../");
}

/// Spaces and `#` in keys are percent-encoded; non-ASCII characters are left as-is
#[test]
fn hrefs_are_percent_encoded() {
    assert_eq!(href("index", "café page", "index"), "café%20page/");
    assert_eq!(href("index", "a#b", "index"), "a%23b/");
}

/// The resolver: recognized targets get a URL, unrecognized ones record a red link
#[test]
fn the_resolver_links_inside_the_site_and_reports_the_rest() {
    let (_dir, site) = site_of(&[
        "index.orionml",
        "guide/getting-started.orionml",
        "manual/install.orionml",
    ]);
    let site = Arc::new(site);
    let missing = Arc::new(Mutex::new(Vec::new()));

    let index = site.by_key("index").expect("has home page").clone();
    let home = Links::for_page(site.clone(), &index, missing.clone());
    let html = home.resolve("guide/getting-started").expect("resolves");
    let ResolvedLink::Link { url, .. } = html else {
        panic!("should produce a URL");
    };
    assert_eq!(url, "guide/getting-started/");
    assert!(home.resolve("missing-page").is_none());
    assert!(missing.lock().expect("lock acquired").len() == 1);

    let deep = site
        .by_key("guide/getting-started")
        .expect("has that page")
        .clone();
    let inside = Links::for_page(site, &deep, missing.clone());
    let ResolvedLink::Link { url, .. } = inside.resolve("manual/install").expect("resolves") else {
        panic!("should produce a URL");
    };
    assert_eq!(url, "../../manual/install/");
}

/// Bare filenames like `[[getting-started]]`: recognized when unique across the site, **not guessed** when
/// there are several
#[test]
fn a_bare_file_name_works_only_when_it_is_unambiguous() {
    let (_dir, site) = site_of(&[
        "index.orionml",
        "guide/getting-started.orionml",
        "manual/getting-started.orionml",
    ]);
    let site = Arc::new(site);
    let missing = Arc::new(Mutex::new(Vec::new()));

    let home = Page {
        source: PathBuf::from("index.orionml"),
        key: "index".to_string(),
        output: output_of("index", "index"),
    };
    let links = Links::for_page(site, &home, missing.clone());
    assert!(
        links.resolve("getting-started").is_none(),
        "should not pick one for the author when names collide"
    );

    let report = missing.lock().expect("lock acquired").clone();
    assert_eq!(report.len(), 1);
    assert!(report[0].why.contains("several pages"), "{report:?}");
    assert!(
        report[0].why.contains("manual/getting-started"),
        "{report:?}"
    );
}

/// A bare filename must resolve to the **only** page with that name
#[test]
fn a_bare_file_name_finds_the_only_page_with_that_name() {
    let (_dir, site) = site_of(&["index.orionml", "guide/getting-started.orionml"]);
    let site = Arc::new(site);
    let missing = Arc::new(Mutex::new(Vec::new()));
    let page = site.by_key("index").expect("has home page").clone();

    let ResolvedLink::Link { url, attributes } = Links::for_page(site, &page, missing.clone())
        .resolve("getting-started")
        .expect("resolves")
    else {
        panic!("should produce a URL");
    };
    assert_eq!(url, "guide/getting-started/");
    assert_eq!(
        attributes,
        vec![(
            "data-orionml-page".to_string(),
            "guide/getting-started".to_string()
        )]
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

    assert!(links.resolve("template:card").is_none());
    assert!(missing.lock().expect("lock acquired").is_empty());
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

    links.resolve("missing-page");
    links.resolve("missing-page");
    assert_eq!(missing.lock().expect("lock acquired").len(), 1);
}

/// `[interwiki]` links: `[[namespace:NAME]]` resolves to a URL template, gets the interwiki
/// class/data attribute and is not recorded as a red link
#[test]
fn interwiki_links_use_configured_namespaces() {
    let (_dir, site) = site_of(&["index.orionml"]);
    let site = Arc::new(site);
    let missing = Arc::new(Mutex::new(Vec::new()));
    let page = site.by_key("index").expect("has home page").clone();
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
        .expect("interwiki link should resolve")
    else {
        panic!("should produce a link");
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
        .expect("appends page name when $1 is missing")
    else {
        panic!("should produce a link");
    };
    assert_eq!(url, "https://example.com/docs/guide/intro");

    let ResolvedLink::Link { url, .. } = links
        .resolve("wikipedia:Category:Rust")
        .expect("colons are allowed in page names")
    else {
        panic!("should produce a link");
    };
    assert_eq!(url, "https://en.wikipedia.org/wiki/Category%3ARust");

    assert!(links.resolve("unknown:Rust").is_none());
    assert_eq!(missing.lock().expect("lock acquired").len(), 1);
}
