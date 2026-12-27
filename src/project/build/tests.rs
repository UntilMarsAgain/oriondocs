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
    let dir = tempfile::tempdir().expect("can create temp directory");
    let staging = staging_dir(&dir.path().join("café")).expect("can compute");
    let name = staging
        .file_name()
        .expect("has a name")
        .to_string_lossy()
        .into_owned();
    assert!(name.starts_with(".oriondocs-tmp-"), "{name}");
    assert!(name.is_ascii(), "{name}");
}

/// A small site: an index plus two pages, a guide/entry page and a manual page
fn site_of(files: &[&str]) -> (tempfile::TempDir, Site) {
    let dir = tempfile::tempdir().expect("can create temp directory");
    for file in files {
        let path = dir.path().join(file);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("can create directory");
        }
        std::fs::write(&path, "# Page").expect("can write");
    }
    let site = Site::collect(dir.path(), "index").expect("can scan");
    (dir, site)
}

/// A generated table-of-contents page: after `insert`, both navigation and in-site links can reach it
#[test]
fn an_inserted_page_lands_in_the_site() {
    let (_dir, mut site) = site_of(&["index.orionml", "guide/getting-started.orionml"]);
    site.insert(Page {
        source: PathBuf::new(),
        key: "contents".to_string(),
        output: output_of("contents", "index"),
    })
    .expect("can insert");
    assert!(site.by_key("contents").is_some(), "{:?}", site.pages());
    assert_eq!(site.pages().len(), 3);

    // Colliding with an existing key is an error — the generated page must not silently overwrite an author-written page
    let mut again = site.clone();
    let error = again
        .insert(Page {
            source: PathBuf::new(),
            key: "contents".to_string(),
            output: output_of("contents", "index"),
        })
        .expect_err("duplicate key should error");
    assert!(error.contains("contents"), "{error}");
}

/// Navigation resolution: strings follow the `[[name]]` rules, single-entry maps resolve by key, and the TOC button is appended automatically at the end
#[test]
fn nav_resolves_against_the_site_and_appends_the_toc_button() {
    let (_dir, site) = site_of(&[
        "index.orionml",
        "guide/getting-started.orionml",
        "manual.orionml",
    ]);
    let resolved = resolve_nav(
        &[
            NavEntry::SameName("manual".to_string()),
            NavEntry::Named(BTreeMap::from([(
                "guide".to_string(),
                "guide/getting-started".to_string(),
            )])),
        ],
        "contents",
        &site,
    )
    .expect("all resolve");
    assert_eq!(
        resolved,
        vec![
            leaf("manual", "manual"),
            leaf("guide", "guide/getting-started"),
            // Automatically appended TOC button
            leaf("contents", "contents"),
        ]
    );

    // If the author already points to the TOC page, do not append it again — two buttons would be redundant
    let mut site = site;
    site.insert(Page {
        source: PathBuf::new(),
        key: "contents".to_string(),
        output: output_of("contents", "index"),
    })
    .expect("can insert");
    let resolved = resolve_nav(
        &[NavEntry::Named(BTreeMap::from([(
            "All pages".to_string(),
            "contents".to_string(),
        )]))],
        "contents",
        &site,
    )
    .expect("resolves");
    assert_eq!(resolved.len(), 1, "{resolved:?}");

    // Anything unresolvable is an error, and the error includes that entry
    let error = resolve_nav(&[NavEntry::SameName("missing-page".to_string())], "", &site)
        .expect_err("should error");
    assert!(error.contains("missing-page"), "{error}");
    let error = resolve_nav(
        &[NavEntry::Named(BTreeMap::from([(
            "Alias".to_string(),
            "guide/missing".to_string(),
        )]))],
        "",
        &site,
    )
    .expect_err("should error");
    assert!(error.contains("guide/missing"), "{error}");
}

/// Navigation for a single page: hrefs are relative to that page, and the current page only adds `aria-current`
#[test]
fn nav_for_marks_the_current_page_and_uses_relative_hrefs() {
    let list = vec![leaf("Home", "index"), leaf("manual", "manual")];
    let on_manual = nav_for(&list, "manual", "index");
    assert_eq!(on_manual.len(), 2);
    // Manual → index: go up one level to the root
    assert_eq!(on_manual[0].href, "../");
    assert!(!on_manual[0].active);
    // Manual → manual: go up one level then enter the directory — links between pages are always relative
    assert_eq!(on_manual[1].href, "../manual/");
    assert!(on_manual[1].active);

    let on_index = nav_for(&list, "index", "index");
    // Index → index: the href is the current directory itself
    assert_eq!(on_index[0].href, "./");
    assert!(on_index[0].active);
    // Index → manual: enter the directory directly
    assert_eq!(on_index[1].href, "manual/");
    assert!(!on_index[1].active);
}

/// Nested navigation: a parent with both page and children gets an automatic "Overview", and multi-level menus follow the tree
#[test]
fn nav_resolves_nested_menus_and_supplies_the_overview() {
    let (_dir, site) = site_of(&[
        "index.orionml",
        "guide/getting-started.orionml",
        "guide/installation.orionml",
        "guide/plugins.orionml",
        "contents.orionml",
    ]);
    let resolved = resolve_nav(
        &[NavEntry::Node(NavNode {
            label: "Guide".to_string(),
            page: Some("guide/getting-started".to_string()),
            overview: Some("Overview".to_string()),
            children: vec![
                NavEntry::Node(NavNode {
                    label: "Installation".to_string(),
                    page: Some("guide/installation".to_string()),
                    overview: None,
                    children: Vec::new(),
                }),
                NavEntry::Node(NavNode {
                    label: "Advanced".to_string(),
                    page: None,
                    overview: None,
                    children: vec![NavEntry::Node(NavNode {
                        label: "Plugins".to_string(),
                        page: Some("guide/plugins".to_string()),
                        overview: None,
                        children: Vec::new(),
                    })],
                }),
            ],
        })],
        "contents",
        &site,
    )
    .expect("all resolve");
    assert_eq!(resolved[0].label, "Guide");
    assert_eq!(resolved[0].target.as_deref(), Some("guide/getting-started"));
    assert_eq!(resolved[0].overview.as_deref(), Some("Overview"));
    assert_eq!(resolved[0].children.len(), 2);
    assert_eq!(resolved[0].children[1].children[0].label, "Plugins");
    // The TOC page is not in the config, so it is appended at the end of the top level
    assert_eq!(resolved.last().unwrap().label, "contents");

    let on_intro = nav_for(&resolved, "guide/getting-started", "index");
    let guide = &on_intro[0];
    assert_eq!(guide.href, "", "parent item is a menu heading with no link");
    assert!(!guide.active);
    assert_eq!(guide.children[0].label, "Overview");
    assert!(
        guide.children[0].active,
        "current page is on the Overview child item"
    );
    assert_eq!(guide.children[0].href, "../../guide/getting-started/");
    assert_eq!(guide.children[1].href, "../../guide/installation/");
    assert_eq!(guide.children[2].children[0].href, "../../guide/plugins/");
}

/// When the TOC page is already nested in a submenu, do not add a duplicate entry at the top level
#[test]
fn nav_finds_the_toc_page_at_any_depth() {
    let (_dir, site) = site_of(&["index.orionml", "contents.orionml"]);
    let resolved = resolve_nav(
        &[NavEntry::Node(NavNode {
            label: "More".to_string(),
            page: None,
            overview: None,
            children: vec![leaf_entry("All pages", "contents")],
        })],
        "contents",
        &site,
    )
    .expect("resolves");
    assert_eq!(resolved.len(), 1);
    assert_eq!(resolved[0].children[0].target.as_deref(), Some("contents"));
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
    let (_dir, site) = site_of(&["index.orionml", "guide/getting-started.orionml"]);
    let body = toc_body(&site, "Bridge Notes", "contents");
    assert!(body.contains("<ul class=\"orionml-toc-page\">"), "{body}");
    assert!(
        body.contains(">Bridge Notes<"),
        "home page should show the site name: {body}"
    );
    assert!(body.contains(">getting-started<"), "{body}");
    assert!(
        body.contains("guide/getting-started"),
        "the key should be shown next to the link: {body}"
    );
    // Links are relative to the TOC page: it lives under the site's TOC output directory, so returning to the index goes up one level
    assert!(body.contains(r#"href="../""#), "{body}");
    assert!(
        body.contains(r#"href="../guide/getting-started/""#),
        "{body}"
    );
}

/// A temporary site per project: the skeleton created by `init` is already buildable
fn scaffold() -> (tempfile::TempDir, Project) {
    let dir = tempfile::tempdir().expect("can create temp directory");
    let root = dir.path().join("site");
    crate::project::init::run(&Init {
        dir: Some(root.clone()),
        name: Some("Test Site".to_string()),
    })
    .expect("can create");
    (dir, Project::load(&root).expect("this is a project"))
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
        project.pages_dir().join("guide.orionml"),
        "# Guide\n\n## Installation\n\n### Details\n",
    )
    .expect("can write");
    std::fs::write(
        project.pages_dir().join("blank.orionml"),
        "# Blank\n\nOnly one paragraph of body text.\n",
    )
    .expect("can write");

    build_into(&project, &build_options(), &project.site_dir()).expect("can build");

    let page =
        std::fs::read_to_string(project.site_dir().join("guide/index.html")).expect("can read");
    assert!(
        page.contains(r#"<aside class="orionml-toc orionml-toc--wide">"#),
        "{page}"
    );
    assert!(page.contains(r##"href="#installation""##), "{page}");
    assert!(page.contains(r##"href="#details""##), "{page}");
    assert!(
        page.contains(r#"<summary class="orionml-toc__summary">On this page</summary>"#),
        "{page}"
    );
    // The TOC comes before the body (its column is on the left on wide screens)
    assert!(
        page.find("orionml-toc").expect("has TOC")
            < page
                .find(r#"<article class="orionml-content">"#)
                .expect("has body"),
        "{page}"
    );

    let plain =
        std::fs::read_to_string(project.site_dir().join("blank/index.html")).expect("can read");
    assert!(
        !plain.contains("orionml-toc"),
        "a page with only an h1 should not have an empty TOC: {plain}"
    );
}

/// Narrow-screen collapsing relies on CSS switching between two structures, not JS: the breakpoint, hiding the wide variant, and showing details must all be present
#[test]
fn the_stylesheet_collapses_the_sidebar_at_the_narrow_breakpoint() {
    let css = crate::render::page::default_site_css();
    let narrow = css
        .find("@media (max-width: 99.99rem)")
        .expect("narrow breakpoint should be present");
    let narrow: String = css[narrow..].chars().take(900).collect();
    assert!(narrow.contains(".orionml-toc--wide {"), "{narrow}");
    assert!(narrow.contains("display: none;"), "{narrow}");
    assert!(narrow.contains(".orionml-toc--narrow {"), "{narrow}");
    assert!(narrow.contains("display: block;"), "{narrow}");
    assert!(narrow.contains(".orionml-toc__summary"), "{narrow}");

    // Do not print the TOC on paper
    let print = css
        .rfind("@media print")
        .expect("print rule should be present");
    let print: String = css[print..].chars().take(300).collect();
    assert!(print.contains(".orionml-toc {"), "{print}");
    assert!(print.contains("display: none;"), "{print}");
}
