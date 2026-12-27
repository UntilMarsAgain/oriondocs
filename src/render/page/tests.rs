use super::*;

fn page<'a>(body: &'a str, assets: Assets) -> Page<'a> {
    Page {
        title: "某篇笔记",
        lang: Some("zh-Hans"),
        theme: None,
        chrome: Chrome::default(),
        canonical: Canonical::default(),
        favicon: None,
        body,
        toc: "",
        extra_css: &[],
        extra_js: &[],
        assets,
        external_script: ExternalScript::Cdn,
        features: orionml::Features::default(),
        env_json: "",
    }
}

/// Site page: the variant with the top bar
fn site_page<'a>(body: &'a str) -> Page<'a> {
    Page {
        chrome: Chrome {
            name: "某站点".to_string(),
            description: "一句话说明".to_string(),
            ..Chrome::default()
        },
        ..page(body, Assets::Linked(ASSET_DIR.to_string()))
    }
}

/// What `--full` produces is a **whole page**: it starts with `<!DOCTYPE` and includes the styles, scripts, and body —
/// if any of these is missing the page still renders, but it is bare, unclickable, or empty
#[test]
fn a_full_document_carries_the_stylesheet_the_script_and_the_body() {
    let html = document(&page("<p>正文</p>", Assets::Inline));
    assert!(html.starts_with("<!DOCTYPE html>"), "{html}");
    assert!(html.contains(".orionml-content"), "样式没进页面");
    assert!(
        html.contains("box-sizing: border-box"),
        "浏览器 reset 没进页面"
    );
    assert!(html.contains("max-width: 1080px"), "1080px 限宽没进页面");
    assert!(html.contains("tabs__tab--on"), "脚本没进页面");
    assert!(html.contains("<p>正文</p>"), "{html}");
}

/// "Readable" and "usable" are two different things — without the script, tabs cannot be clicked, yet the page still "looks right".
/// This test pins **that the script is present**, not that it "works"; the latter depends on conventions such as
/// the `::tabs` buttons carrying `data-orionml-block` — and even that is only a structural clue.
#[test]
fn the_script_is_there_so_the_page_is_usable() {
    let html = document(&page("<div class=\"orionml-tabs\"></div>", Assets::Inline));
    assert!(html.contains("DOMContentLoaded"), "{html}");
    assert!(html.contains("tabs__tab--on"), "{html}");
}

/// The navbox toggle must also be wired up — the same division of labor as with tabs
#[test]
fn the_script_binds_the_navbox_toggle_too() {
    let js = default_js();
    assert!(js.contains(".orionml-navbox__toggle"), "{js}");
    assert!(js.contains(".orionml-navbox__body"), "{js}");
    assert!(js.contains("initNavbox"), "{js}");
}

/// The theme toggle choice must be remembered across reloads: the script must read/write localStorage and bind the button.
#[test]
fn the_script_persists_the_theme_choice() {
    let js = default_js();
    for needle in [
        "THEME_KEY",
        "orionml-theme",
        "localStorage",
        "data-orionml-theme-toggle",
        "applyStoredTheme",
        "bindThemeToggles",
    ] {
        assert!(js.contains(needle), "脚本里少了 {needle}");
    }
}

/// Public variant runtime: page scripts can read the environment, run/mark assets, and listen for changes
#[test]
fn the_script_exposes_the_variant_runtime() {
    let js = default_js();
    for needle in [
        "window.orionmlEnv",
        "window.orionmlVariants",
        "hasRun",
        "runCount",
        "markRun",
        "orionml:variantchange",
        "orionml:variantmount",
        "data-orionml-asset",
        "data-orionml-once",
    ] {
        assert!(js.contains(needle), "脚本里少了 {needle}");
    }
}

/// **The button label must change with the state.** Without this step, the button stays on "Show"
/// while the content is already expanded — the page looks normal, but the label is lying.
#[test]
fn the_navbox_state_is_swapped_by_the_script() {
    let js = default_js();
    let init = js
        .split("function initNavbox")
        .nth(1)
        .expect("脚本里该有 initNavbox");
    assert!(init.contains("orionmlState"), "{init}");
    assert!(init.contains("collapsed"), "{init}");
}

/// The entire `<html …>` line. The theme attribute can only appear on this line — any other `data-orionml-theme`
/// in the body belongs to selectors in the inlined stylesheet itself (all in `orionml.css`), and is unrelated to whether the attribute is present
fn html_tag(html: &str) -> &str {
    html.lines()
        .find(|line| line.starts_with("<html"))
        .expect("<html> 这一行")
}

/// The theme must land on `<html>` — the two color sections select via `:root[data-orionml-theme]`,
/// and if it lands elsewhere (or not at all), the theme becomes a value nobody listens to
#[test]
fn a_theme_lands_on_the_html_element() {
    let html = document(&Page {
        theme: Some("dark"),
        ..page("x", Assets::Inline)
    });
    assert_eq!(
        html_tag(&html),
        r#"<html lang="zh-Hans" data-orionml-theme="dark">"#
    );
}

/// When no language is provided, do not write `<html lang>` — consistent with the config's "omit if not specified"
#[test]
fn a_missing_lang_leaves_the_html_element_without_lang() {
    let html = document(&Page {
        lang: None,
        ..page("x", Assets::Inline)
    });
    assert_eq!(html_tag(&html), "<html>");

    // An empty string is treated as absent too
    let blank = document(&Page {
        lang: Some("   "),
        ..page("x", Assets::Inline)
    });
    assert_eq!(html_tag(&blank), "<html>");
}

/// Titles are often filenames, where `&` and quotes are common — without escaping they cannot go into an attribute
#[test]
fn the_title_is_escaped_into_the_attribute() {
    let html = document(&Page {
        title: r#"a"b&c<d"#,
        ..page("x", Assets::Inline)
    });
    assert!(
        html.contains("<title>a&quot;b&amp;c&lt;d</title>"),
        "{html}"
    );
    assert!(!html.contains("b&c<d"), "{html}");
}

/// Strings outside the whitelist **never reach the attribute** — a clever quote plus `onload` now has no chance:
/// it is either `light` / `dark`, or the whole attribute does not appear
#[test]
fn a_value_outside_the_theme_whitelist_never_reaches_the_html_element() {
    let html = document(&Page {
        theme: Some("dark\" onload=\"alert(1)"),
        ..page("x", Assets::Inline)
    });
    assert!(!html_tag(&html).contains("data-orionml-theme"), "{html}");
    assert!(!html.contains("onload"), "{html}");
}

/// `theme = "system"` is the same as **not specifying it**: no attribute lands on `<html>`, so light/dark is determined
/// on the fly by `prefers-color-scheme` (the `@media` rule in `orionml.css`);
/// the two pinned themes still get the attribute as before
#[test]
fn system_theme_leaves_the_html_element_without_an_attribute() {
    for theme in [None, Some("system")] {
        let html = document(&Page {
            theme,
            ..site_page("x")
        });
        assert!(!html_tag(&html).contains("data-orionml-theme"), "{theme:?}");
    }

    let pinned = document(&Page {
        theme: Some("light"),
        ..site_page("x")
    });
    assert_eq!(
        html_tag(&pinned),
        r#"<html lang="zh-Hans" data-orionml-theme="light">"#,
        "钉死的那个该照旧"
    );
}

/// Only sites that leave the theme to `system` get a toggle; sites pinned to light/dark have nothing to switch.
/// The button itself does not change the attribute on `<html>` — that is done by `orionml.js` on click/storage restore.
#[test]
fn only_the_system_theme_gets_a_toggle() {
    let system = document(&Page {
        theme: Some("system"),
        ..site_page("x")
    });
    assert!(
        system.contains("class=\"orionml-theme-toggle\""),
        "{system}"
    );
    assert!(system.contains("data-orionml-theme-toggle"), "{system}");
    assert!(
        system.contains("aria-label=\"Toggle light/dark theme\""),
        "{system}"
    );
    assert!(
        !html_tag(&system).contains("data-orionml-theme="),
        "{system}"
    );

    for theme in [None, Some("light"), Some("dark")] {
        let html = document(&Page {
            theme,
            ..site_page("x")
        });
        assert!(
            !html.contains("data-orionml-theme-toggle"),
            "只有 system 该有开关：{theme:?}"
        );
    }

    // Single-file `--full` does not include `site.css`, so the button styling is not there; only the site shell generates the toggle.
    let inline = document(&Page {
        theme: Some("system"),
        ..page("x", Assets::Inline)
    });
    assert!(
        !inline.contains("<button class=\"orionml-theme-toggle\""),
        "单文件页面没有站点外壳，不该生成开关"
    );
}

/// The page shell needs a no-JS fallback: tabs and collapsed navbox are expanded by `<noscript>`
#[test]
fn the_shell_has_a_no_js_fallback() {
    let html = document(&site_page("x"));
    assert!(html.contains("<noscript>"), "{html}");
    assert!(html.contains(".orionml-tabs__panel[hidden]"), "{html}");
    assert!(
        html.contains(".orionml-navbox[data-orionml-state='collapsed'] > .orionml-navbox__body"),
        "{html}"
    );
}

/// The linked-assets path: the page has just one `<link>` and one `<script src>`, and assets are copied out by `copy_assets`
#[test]
fn linked_assets_point_at_the_copied_files() {
    let html = document(&page("x", Assets::Linked(ASSET_DIR.to_string())));
    assert!(
        html.contains(r#"<link rel="stylesheet" href="assets/orionml.css">"#),
        "{html}"
    );
    assert!(
        html.contains(r#"<script src="assets/orionml.js" data-orionml-version="0.1.0" data-orionml-mode="linked" data-orionml-runtime="orionml"></script>"#),
        "{html}"
    );
    // None of the inlined copies should be present (`<noscript>` still has a small fallback CSS chunk, which is not body styling)
    assert!(!html.contains("--orionml-bg"), "{html}");
    assert!(html.contains("x"), "{html}");
}

/// The assets really are copied out, while the template **does not** go along — it is a template, not an asset
#[test]
fn the_assets_are_copied_out_but_the_template_stays() {
    let dir = tempfile::tempdir().expect("造得出临时目录");
    let copied = copy_assets(dir.path()).expect("拷得动");

    // Body stylesheet, site shell, script — just these three
    assert_eq!(copied, 3, "一份正文 css、一份站点 css、一个 js");
    assert!(dir.path().join("assets/orionml.css").is_file());
    assert!(dir.path().join("assets/site.css").is_file());
    assert!(dir.path().join("assets/orionml.js").is_file());
    assert!(
        !dir.path().join("assets/page.css").exists(),
        "page.css 只给 --full 内联，不该拷进站点"
    );
    assert!(
        !dir.path().join("assets/template.html").exists(),
        "模板不该进产物"
    );
    // The copied bytes are the same as the embedded ones
    assert_eq!(
        std::fs::read_to_string(dir.path().join("assets/orionml.js")).expect("读得动"),
        default_js()
    );
}

/// The site shell is **only referenced in a build**. `render --full` is a self-contained single-file page,
/// with no top bar and no sidebar column
#[test]
fn the_site_shell_only_shows_up_in_a_built_site() {
    let built = document(&site_page("x"));
    assert!(built.contains(r#"href="assets/site.css""#), "{built}");
    let css = asset(SITE_CSS);
    for needle in ["1080px", ".orionml-bar", ".orionml-foot", ".orionml-main"] {
        assert!(css.contains(needle), "site.css 里少了 {needle}");
    }

    let standalone = document(&page("x", Assets::Inline));
    // A single-file page has no external `site.css` link — body styles are inlined into `<style>`
    assert!(
        !standalone.contains(r#"href="assets/site.css""#),
        "{standalone}"
    );
    assert!(
        standalone.contains("max-width: 1080px"),
        "单文件页面该由 page.css 限宽"
    );
    // The criterion is a **class selector** (include the dot): the palette contains two `--orionml-bar-*` variables
    // that ship with `orionml.css` on every page, but a single-file page has no top bar at all
    assert!(!standalone.contains(".orionml-bar"), "单文件页面不该带顶栏");
}

/// A site page places the sidebar table of contents before the article; a single-file page must not show it even if the caller passes a TOC —
/// "whether there is a site" is determined by how assets enter the page, not by the caller remembering to pass an empty string
#[test]
fn a_site_page_puts_the_sidebar_before_the_article_and_full_ignores_it() {
    let toc = r#"<aside class="orionml-toc orionml-toc--wide">目录</aside>"#;
    let html = document(&Page {
        toc,
        ..site_page("x")
    });
    let toc_at = html.find("orionml-toc").expect("站点页面该有目录");
    let article_at = html
        .find(r#"<article class="orionml-content">"#)
        .expect("有正文");
    assert!(toc_at < article_at, "目录该在正文之前：{html}");
    assert!(html.contains(toc), "{html}");

    let standalone = document(&Page {
        toc,
        ..page("x", Assets::Inline)
    });
    assert!(
        !standalone.contains(r#"class="orionml-toc"#),
        "单文件页面不该带目录标记：{standalone}"
    );
}

/// When there are no linkable headings, the shell should not leave an empty TOC box
#[test]
fn a_site_page_without_a_sidebar_renders_no_toc_container() {
    let html = document(&site_page("x"));
    // Match only markup, not class names in styles: `orionml.css` always carries the `.orionml-toc` rules
    assert!(!html.contains(r#"class="orionml-toc"#), "{html}");
}

/// The card has its own horizontal padding; `width: 100%` must include the padding in the box,
/// otherwise the card's right edge pushes past the article column and the whole page gets a horizontal scrollbar.
#[test]
fn the_content_card_counts_its_own_padding() {
    let css = asset(SITE_CSS);
    let start = css
        .find(".orionml-main > .orionml-content {")
        .expect("正文卡片的规则还在");
    let end = start + css[start..].find('}').expect("正文卡片的规则没有结束");
    let block = &css[start..end];
    assert!(
        block.contains("box-sizing: border-box"),
        "正文卡片没有把 padding 算进 100% 宽度，窄屏会横向溢出：\n{block}"
    );
}

/// The layout half: on wide screens the TOC sits beside the article; on narrow screens it becomes one column
#[test]
fn the_site_shell_lays_the_sidebar_beside_the_article() {
    let css = asset(SITE_CSS);
    assert!(css.contains(".orionml-main > .orionml-toc--wide"), "{css}");
    assert!(css.contains("@media (min-width: 100rem)"), "{css}");
    assert!(
        css.contains("grid-template-columns: 0 minmax(0, 1fr);"),
        "{css}"
    );
    assert!(css.contains("margin-right: 1.75rem;"), "{css}");
}

/// The top bar carries the site name, the tagline description, and (if provided) the repository link; with an empty site name there is no top bar
#[test]
fn the_top_bar_carries_the_configured_phrases() {
    let html = document(&site_page("x"));
    assert!(
        html.contains("<span class=\"orionml-bar__title\">某站点</span>"),
        "{html}"
    );
    assert!(
        html.contains("<span class=\"orionml-bar__desc\">一句话说明</span>"),
        "{html}"
    );
    // The top bar is above the article
    assert!(
        html.find("orionml-bar").expect("有顶栏")
            < html
                .find(r#"<article class="orionml-content">"#)
                .expect("有正文")
    );

    // Without a site name there is no top bar — the tagline and repository link disappear with it
    let nameless = document(&Page {
        chrome: Chrome {
            name: "   ".to_string(),
            description: "有说明也没用".to_string(),
            repo_url: "https://example.com".to_string(),
            copyright: "有版权也没用".to_string(),
            ..Chrome::default()
        },
        ..site_page("x")
    });
    assert!(!nameless.contains("orionml-bar"), "{nameless}");
}

/// The icon **next to** the site name in the top bar: if configured there is an `<img>`, grouped with the site name
/// (`.orionml-bar__brand`); if not configured there is no `<img>`, and everything else is unchanged
#[test]
fn a_logo_sits_next_to_the_site_name() {
    let with_logo = document(&Page {
        chrome: Chrome {
            logo: "assets/logo.svg".to_string(),
            ..site_page("x").chrome
        },
        ..site_page("x")
    });
    // Image first, name second, grouped together — if they were two separate flex items, the image would need its own align-self
    assert!(
        with_logo.contains(concat!(
            r#"<span class="orionml-bar__brand">"#,
            r#"<img class="orionml-bar__logo" src="assets/logo.svg" alt="">"#,
            r#"<span class="orionml-bar__title">某站点</span></span>"#,
        )),
        "{with_logo}"
    );

    // Without a logo, there is no `<img>`, while the site name remains
    let without = document(&site_page("x"));
    assert!(!without.contains("orionml-bar__logo"), "{without}");
    assert!(
        without.contains("<span class=\"orionml-bar__title\">某站点</span>"),
        "不配 logo 不该动站点名：{without}"
    );
}

/// The icon URL must be escaped — same rule as favicon: config is human-written, and a single quote can truncate
/// the attribute (the `onload=` kind)
#[test]
fn the_logo_href_is_escaped() {
    let html = document(&Page {
        chrome: Chrome {
            logo: "assets/x\" onload=\"alert(1)".to_string(),
            ..site_page("x").chrome
        },
        ..site_page("x")
    });
    assert!(!html.contains("onload=\"alert"), "{html}");
    assert!(html.contains("&quot;"), "{html}");
}

/// Nav bar: every item is the **same link button**; only the current page adds `aria-current`
/// (semantics, not color); with no navigation, that row is not rendered
#[test]
fn the_nav_bar_gives_every_item_the_same_class_and_only_marks_the_current_one() {
    let html = document(&Page {
        chrome: Chrome {
            name: "某站点".to_string(),
            nav: vec![
                NavLink {
                    label: "首页".to_string(),
                    href: "./".to_string(),
                    active: true,
                    children: Vec::new(),
                },
                NavLink {
                    label: "指南".to_string(),
                    href: "指南/".to_string(),
                    active: false,
                    children: Vec::new(),
                },
            ],
            ..Chrome::default()
        },
        ..site_page("x")
    });
    assert!(
        html.contains("<a class=\"orionml-nav__link\" href=\"./\" aria-current=\"page\">首页</a>"),
        "{html}"
    );
    assert!(
        html.contains("<a class=\"orionml-nav__link\" href=\"指南/\">指南</a>"),
        "{html}"
    );
    // The current page **must not** get an extra class over the others — "giving it separate styling" is exactly what this pins down
    assert!(!html.contains("--active"), "{html}");
    // Same on the style side: if HTML has no such class, keeping it in CSS is a dead rule
    assert!(
        !asset(SITE_CSS).contains("orionml-nav__link--active"),
        "site.css 里还留着 --active 那条选择器"
    );
    // Navigation is in the top bar, above the article
    assert!(
        html.find("orionml-nav").expect("有导航")
            < html
                .find(r#"<article class="orionml-content">"#)
                .expect("有正文"),
        "{html}"
    );
    // With no navigation, that row is not rendered
    let plain = document(&site_page("x"));
    assert!(!plain.contains("orionml-nav__link"), "{plain}");
}

/// Navigation items with children render as `<details>` dropdowns; parent items are not links, and nested menus recursively wrap `<ul>`
#[test]
fn the_nav_bar_renders_dropdowns_and_nested_menus() {
    let html = document(&Page {
        chrome: Chrome {
            name: "某站点".to_string(),
            nav: vec![NavLink {
                label: "指南".to_string(),
                href: String::new(),
                active: false,
                children: vec![
                    NavLink {
                        label: "总览".to_string(),
                        href: "./".to_string(),
                        active: true,
                        children: Vec::new(),
                    },
                    NavLink {
                        label: "进阶".to_string(),
                        href: String::new(),
                        active: false,
                        children: vec![NavLink {
                            label: "插件".to_string(),
                            href: "进阶/插件/".to_string(),
                            active: false,
                            children: Vec::new(),
                        }],
                    },
                ],
            }],
            ..Chrome::default()
        },
        ..site_page("x")
    });
    assert!(
        html.contains("<nav class=\"orionml-nav\" aria-label=\"Main navigation\">"),
        "{html}"
    );
    assert!(
        html.contains("<div class=\"orionml-nav__inner\">\n<ul class=\"orionml-nav__list\">"),
        "{html}"
    );
    assert!(
        html.contains("<details class=\"orionml-nav__details\">"),
        "{html}"
    );
    assert!(
        html.contains(
            "orionml-nav__link orionml-nav__summary\">指南<span class=\"orionml-nav__chevron\""
        ),
        "{html}"
    );
    // The parent item has no link of its own; the current page is the child "Overview"
    assert!(!html.contains("href=\"\">指南"), "{html}");
    assert!(html.contains("aria-current=\"page\">总览"), "{html}");
    assert!(html.contains("<ul class=\"orionml-nav__menu\">"), "{html}");
    // Two menu levels: two details elements, the second inside the first one's menu
    assert_eq!(
        html.matches("<details class=\"orionml-nav__details\">")
            .count(),
        2,
        "{html}"
    );
    assert!(
        html.contains("进阶<span class=\"orionml-nav__chevron\""),
        "{html}"
    );
    assert!(html.contains("href=\"进阶/插件/\""), "{html}");
}

/// Text and URLs in nav links must be escaped — config is human-written, and quotes/angle brackets should not leak out
#[test]
fn the_nav_bar_escapes_labels_and_hrefs() {
    let html = document(&Page {
        chrome: Chrome {
            name: "某站点".to_string(),
            nav: vec![NavLink {
                label: "a\"b<c".to_string(),
                href: "x\"y>z/".to_string(),
                active: false,
                children: Vec::new(),
            }],
            ..Chrome::default()
        },
        ..site_page("x")
    });
    assert!(!html.contains("<c"), "{html}");
    assert!(html.contains("a&quot;b&lt;c"), "{html}");
    assert!(html.contains("x&quot;y&gt;z/"), "{html}");
}

/// The bottom bar carries the `copyright` line, and on the right a hardcoded "Generated by oriondocs" link to the repo;
/// **without `copyright` there is no bottom bar** (the same rule as mkdocs)
#[test]
fn the_bottom_bar_carries_the_copyright() {
    let html = document(&site_page("x"));
    assert!(
        !html.contains("orionml-foot"),
        "没写 copyright 就不该有底栏：{html}"
    );

    let with = document(&Page {
        chrome: Chrome {
            copyright: "© 某人".to_string(),
            ..site_page("x").chrome
        },
        ..site_page("x")
    });
    assert!(
        with.contains("<span class=\"orionml-foot__text\">© 某人</span>"),
        "{with}"
    );
    assert!(
        with.contains(
            "<span class=\"orionml-foot__made\">Generated by <a href=\"https://github.com/UntilMarsAgain/oriondocs\" rel=\"noopener\">oriondocs</a></span>"
        ),
        "{with}"
    );
    // The bottom bar is below the article
    assert!(
        with.find("orionml-content").expect("有正文") < with.find("orionml-foot").expect("有底栏"),
        "{with}"
    );
}

/// Repository links accept only http/https — a `javascript:` URL in config would execute on click
#[test]
fn the_repo_link_takes_only_web_urls() {
    for (url, wanted) in [
        ("https://example.com/x", true),
        ("http://example.com", true),
        ("javascript:alert(1)", false),
        ("data:text/html,x", false),
        ("  ", false),
    ] {
        let html = document(&Page {
            chrome: Chrome {
                repo_url: url.to_string(),
                ..site_page("x").chrome
            },
            ..site_page("x")
        });
        assert_eq!(
            html.contains("orionml-bar__repo"),
            wanted,
            "{url:?} 认错了：{html}"
        );
    }
}

/// Without a favicon there is no `<link>`; if provided, it is escaped and written into `href`
#[test]
fn the_favicon_tag_appears_only_when_there_is_one() {
    assert!(
        !document(&site_page("x")).contains("rel=\"icon\""),
        "不该有那个 link"
    );

    let html = document(&Page {
        favicon: Some("assets/图标.svg"),
        ..site_page("x")
    });
    assert!(
        html.contains(r#"<link rel="icon" href="assets/图标.svg">"#),
        "{html}"
    );
    // Quotes inside must not break out
    let hostile = document(&Page {
        favicon: Some("a\"onload=\"alert(1)"),
        ..site_page("x")
    });
    assert!(!hostile.contains("onload=\"alert"), "{hostile}");
}

/// `<meta name="description">` and `<link rel="canonical">` are handled independently
#[test]
fn the_description_and_the_canonical_are_written_out() {
    let html = document(&Page {
        canonical: Canonical {
            root: Some("https://x.github.io/repo/".into()),
            path: "指南/安装/".into(),
        },
        ..site_page("x")
    });
    assert!(
        html.contains(r#"<meta name="description" content="一句话说明">"#),
        "{html}"
    );
    assert!(
        html.contains(r#"<link rel="canonical" href="https://x.github.io/repo/指南/安装/">"#),
        "{html}"
    );
}

/// **No config means no tag** — an empty `content=""` and a canonical pointing to `/`
/// are both harmful: the former makes search engines use an empty phrase as a summary, the latter tells them "the whole site is one page"
#[test]
fn neither_tag_appears_without_the_thing_it_describes() {
    // Neither is configured
    let html = document(&page("x", Assets::Inline));
    assert!(!html.contains("name=\"description"), "没配就不该有：{html}");
    assert!(!html.contains("rel=\"canonical"), "没配就不该有：{html}");

    // Site name configured but no description — the top bar is there, the `<meta>` should not be
    let html = document(&Page {
        chrome: Chrome {
            name: "某站点".into(),
            ..Chrome::default()
        },
        ..site_page("x")
    });
    assert!(html.contains("某站点"), "{html}");
    assert!(!html.contains("name=\"description"), "{html}");

    // Empty strings are treated as not configured too — same rule as the top bar fields
    let html = document(&Page {
        canonical: Canonical {
            root: Some(String::new()),
            path: String::new(),
        },
        ..site_page("x")
    });
    assert!(!html.contains("rel=\"canonical"), "{html}");
}

/// A page's canonical is the site root plus the page (there should not be two trailing `/`)
#[test]
fn a_canonical_is_the_site_root_plus_the_page() {
    let cases = [
        (
            Some("https://x.github.io/repo/"),
            "",
            "https://x.github.io/repo/",
        ),
        // A missing trailing `/` is accepted too — and concatenation neither drops nor duplicates it
        (
            Some("https://x.github.io/repo"),
            "指南/",
            "https://x.github.io/repo/指南/",
        ),
        (None, "指南/", ""),
    ];
    for (root, path, expected) in cases {
        let url = Canonical {
            root: root.map(String::from),
            path: path.to_string(),
        }
        .url();
        if expected.is_empty() {
            assert_eq!(url, None, "没配 site_url 就没有 canonical");
        } else {
            assert_eq!(
                url.as_deref(),
                Some(expected),
                "root={root:?} path={path:?}"
            );
        }
    }
}

/// Those phrases are **plain text**: escaped and inserted verbatim into the page, never turned into tags or links
#[test]
fn the_bar_phrases_are_escaped_not_rendered() {
    let html = document(&Page {
        chrome: Chrome {
            name: "<script>alert(1)</script>".to_string(),
            ..site_page("x").chrome
        },
        ..site_page("x")
    });
    assert!(!html.contains("<script>alert(1)"), "{html}");
    assert!(html.contains("&lt;script&gt;"), "{html}");
}

/// The default stylesheet must **really be that one**: if empty it still compiles and the page still renders,
/// just naked, and nobody complains
#[test]
fn the_stylesheet_is_embedded_and_not_empty() {
    let css = default_css();
    assert!(css.len() > 500, "{}", css.len());
    assert!(css.contains("body {"), "基础正文排版得有样式");
}

/// If the order inside a stylesheet is wrong, it quietly looks fine:
/// the variables layer must come first (everything later uses `var(--orionml-…)`), and the print layer must come last (it overrides).
#[test]
fn the_stylesheet_keeps_a_meaningful_internal_order() {
    let css = default_css();
    let base = css.find(":root").expect("变量那层");
    let body = css.find("body {").expect("正文");
    let math = css.find(".orionml-math").expect("公式");
    let print = css.find("@media print").expect("打印");
    assert!(base < body, "变量要在用它的那些之前");
    assert!(body < math, "按拼进来的次序");
    assert!(math < print, "打印规则是覆盖，要压过前面的");
}

/// The base stylesheet must cover blocks that do not come from the template — missing a section is silent:
/// the page loses some styling while compilation reports no error.
#[test]
fn the_base_stylesheet_covers_non_template_blocks() {
    let css = default_css();
    for (thing, needle) in [
        ("配色变量", "--orionml-link"),
        ("基础盒子", "code {"),
        ("媒体", "figcaption"),
        ("图与公式", "math--display"),
        ("打印", "@media print"),
    ] {
        assert!(css.contains(needle), "{thing} 没进样式表（少 {needle}）");
    }
}

/// A bare table (the one from markdown, with no class) needs **someone to actually draw borders** —
/// `border-collapse` only answers "how borders merge"; without borders the table is just bare text, in both light and dark
#[test]
fn a_plain_markdown_table_gets_real_borders_from_the_stylesheet() {
    let css = default_css();
    let at = css.find("th,\ntd {").expect("格子那一条");
    let around: String = css[at..].chars().take(160).collect();
    assert!(
        around.contains("border: 1px solid var(--orionml-border);"),
        "格子得有边框线：\n{around}"
    );
    assert!(css.contains("overflow-x: auto;"), "宽内容得有横向滚动的路");
}

/// `body`'s default 8px margin must be removed: in a site the top bar should **hug the window edge**,
/// while the single-file whole page does the same via `page.css`; 8px should not remain around the body.
#[test]
fn the_page_has_no_body_margin_in_a_built_site() {
    let css = asset(SITE_CSS);
    let at = css.find("body {").expect("站点 reset");
    let block: String = css[at..].chars().take(120).collect();
    assert!(block.contains("margin: 0;"), "{block}");
    let page_css = default_page_css();
    assert!(page_css.contains("body {\n  margin: 0;"), "{page_css}");
    assert!(
        page_css.contains("width: 100%") && page_css.contains("max-width: 1080px"),
        "整页正文列应当随窗口收缩，而不是写死宽度：{page_css}"
    );
    // Do not cut another line in the same background: there is no border between the site-name row and the navigation.
    // Navigation is now its own block to create a stacking context for dropdown menus, but that block may only have positioning, not colors/borders.
    let nav_at = css.find(".orionml-nav {").expect("导航那块还在");
    let nav_block: String = css[nav_at..].chars().take(100).collect();
    assert!(
        !nav_block.contains("background") && !nav_block.contains("border"),
        "导航那条不该再单独上色或画线：\n{nav_block}"
    );
    // The page needs margins when printed: the body must not run to the paper edge
    let print_at = css.find("@media print").expect("打印那一段");
    let print_css = &css[print_at..];
    assert!(print_css.contains("padding: 1.5rem;"), "{print_css}");
}

/// The top strip (site-name row + navigation below) is **one colored background**: background comes from
/// `--orionml-bar-bg`, text from `--orionml-bar-fg`. The defaults for both variables live in the `orionml.css` palette,
/// and `theme_color` overrides them — so `site.css` hardcodes no colors at all
#[test]
fn the_top_bar_is_one_colored_strip_read_off_css_variables() {
    let css = asset(SITE_CSS);
    assert!(css.contains("background: var(--orionml-bar-bg)"), "{css}");
    assert!(css.contains("color: var(--orionml-bar-fg)"), "{css}");
    // The nav row is no longer colored on its own: it shares the same background as the site-name row.
    // `--orionml-accent` is a **foreground color** (light blue in dark mode); using it as a background creates a glaring bright band
    assert!(!css.contains("background: var(--orionml-accent)"), "{css}");
}

/// When `theme_color` is configured, it lands as **four layers** of overrides — miss one and a page falls back to default blue:
/// `:root[data-orionml-theme='light']` has higher specificity than `:root`, so pages pinned to light
/// would pick the default back up
#[test]
fn a_configured_theme_color_lands_in_all_four_palette_layers() {
    let color = Color::parse("#123456").expect("合法的十六进制");
    let mut page = site_page("正文");
    page.chrome.theme_color = Some(color);
    let html = document(&page);

    let light = format!(
        "--orionml-bar-bg: {}; --orionml-bar-fg: #ffffff;",
        color.css()
    );
    let dark = format!(
        "--orionml-bar-bg: {}; --orionml-bar-fg: #ffffff;",
        color.darkened().css()
    );
    for needle in [
        format!(":root {{ {light} }}"),
        format!(":root[data-orionml-theme='light'] {{ {light} }}"),
        format!(":root[data-orionml-theme='dark'] {{ {dark} }}"),
    ] {
        assert!(html.contains(&needle), "少了「{needle}」：\n{html}");
    }
    // The system-following layer relies on `prefers-color-scheme` and must be inside the dark media query
    assert!(
        html.contains(&format!(
            "@media (prefers-color-scheme: dark) {{\n  :root {{ {dark} }}"
        )),
        "少了跟随系统那一层：\n{html}"
    );
    // The browser address bar is tinted too — same algorithm, light and dark versions
    assert!(
        html.contains(&format!(
            "<meta name=\"theme-color\" content=\"{}\">",
            color.css()
        )),
        "{html}"
    );
}

/// Without `theme_color` there are **no override layers**: the defaults live in the `orionml.css` palette,
/// so there is no need to carry an identical copy on every page
#[test]
fn no_theme_color_means_no_override_block() {
    let html = document(&site_page("正文"));
    assert!(!html.contains("--orionml-bar-bg"), "{html}");
    assert!(!html.contains("theme-color"), "{html}");
}

/// Text color is chosen by **luminance**: white text on a light background is unreadable (yellow like `#ffd166`)
#[test]
fn a_light_theme_color_gets_dark_text_on_it() {
    let mut page = site_page("正文");
    page.chrome.theme_color = Color::parse("#ffd166");
    let html = document(&page);
    assert!(html.contains("--orionml-bar-fg: #1a1c1f"), "{html}");
}

/// CSS injected by `::css` gets its colors via `var(--orionml-…)`; variable names must match `orionml.css`
#[test]
fn the_palette_variables_are_all_there() {
    let css = default_css() + &default_site_css();
    for name in [
        "--orionml-accent",
        "--orionml-text",
        "--orionml-text-dim",
        "--orionml-link",
        "--orionml-border",
        "--orionml-surface",
        "--orionml-danger",
        // The top-bar background and the text on it — `site.css` hardcodes no colors,
        // so everything relies on these two; the two dark layers need their own copies too
        "--orionml-bar-bg",
        "--orionml-bar-fg",
    ] {
        assert!(css.contains(name), "少了 {name}");
    }
}

/// The inline script must be present in full, and **carry only the bare minimum** — without it the page is unclickable,
/// and adding one more thing decides on the user's behalf
#[test]
fn the_script_is_embedded_and_does_the_minimum() {
    let js = default_js();
    assert!(js.contains("tabs__tab--on"), "{}", js);
    assert!(js.contains("DOMContentLoaded"), "{}", js);
    assert!(js.contains("addEventListener(\"click\""), "点击切换不能少");
    // If the default script added things like arrow keys, animations, or memory, someone would have to strip them out,
    // and removing someone else's behavior is harder than not writing it
    assert!(!js.contains("ArrowRight"), "方向键不该由官方工具来定");
    // The theme toggle is explicitly requested by site config (`theme = "system"`): remembering the choice is official behavior,
    // no longer "extra". Sites pinned to light/dark have no toggle and never touch storage.
    assert!(
        js.contains("localStorage"),
        "system 主题开关要记住上次的选择"
    );
}

/// Every `<script>` on the page carries the generator environment: version and loading mode.
/// Single-file, linked site assets, CDN, and user-supplied scripts all count.
#[test]
fn every_generated_script_carries_the_generator_environment() {
    let html = document(&Page {
        body: "<pre class=\"orionml-mermaid\">graph TD; A-->B;</pre><div class=\"orionml-math\" data-orionml-tex=\"x\"></div><pre class=\"language-rust\">fn main() {}</pre>",
        extra_js: &["// 我自己的".to_string()],
        features: orionml::Features {
            highlight: true,
            math: true,
            mermaid: true,
        },
        ..page("x", Assets::Inline)
    });
    for segment in html.split("<script ").skip(1) {
        let head = &segment[..segment.find('>').expect("script 有开标签")];
        assert!(
            head.contains("data-orionml-version=\"0.1.0\""),
            "脚本少了版本：{head}"
        );
        assert!(head.contains("data-orionml-mode="), "脚本少了模式：{head}");
        assert!(
            head.contains("data-orionml-runtime="),
            "脚本少了运行时：{head}"
        );
    }
    assert!(html.contains("data-orionml-runtime=\"mermaid\""), "{html}");
    assert!(html.contains("data-orionml-runtime=\"katex\""), "{html}");
    assert!(
        html.contains("data-orionml-runtime=\"highlight\""),
        "{html}"
    );
}

/// Extra files come **after** the defaults — on equal specificity the later one wins,
/// so "change it a bit" does not require rewriting the whole default copy
#[test]
fn the_extra_files_come_after_the_defaults() {
    let html = document(&Page {
        extra_css: &["/* 我自己的 */".to_string()],
        extra_js: &["// 我自己的".to_string()],
        ..page("x", Assets::Inline)
    });
    let default_css = html.find("body {").expect("默认样式");
    let page_css = html.find(".orionml-main").expect("整页样式");
    let extra_css = html.find("/* 我自己的 */").expect("附带的样式");
    let default_js = html.find("tabs__tab--on").expect("默认脚本");
    let extra_js = html.find("// 我自己的").expect("附带的脚本");
    assert!(default_css < page_css, "整页样式该在正文样式之后：{html}");
    assert!(page_css < extra_css, "附带的样式该在默认之后：{html}");
    assert!(default_js < extra_js, "附带的脚本该在默认之后：{html}");
}

/// A closing tag in an extra file must not terminate the block early — that is **user-written** and more dangerous than the default.
/// The default stylesheet and the extra one are each their own `<style>` block, so there are two
#[test]
fn the_extra_files_cannot_close_their_own_tags() {
    let html = document(&Page {
        extra_css: &["a{}</style><p>顶出来了</p>".to_string()],
        extra_js: &[r#"var s = "</script>";"#.to_string()],
        ..page("x", Assets::Inline)
    });
    // Default stylesheet, extra stylesheet, plus the small fallback stylesheet in `<noscript>`
    assert_eq!(html.matches("</style>").count(), 3, "{html}");
    // The user's half closing tag is stripped, and the remaining text stays in the style block as harmless CSS text
    assert!(
        !html.contains("a{}</style>"),
        "附带的样式提前收尾了：{html}"
    );
    assert!(!html.contains(r#"</script>";"#), "{html}");
}

/// Placeholders are filled in **one pass**: `{{title}}` in the body must not be replaced
#[test]
fn the_body_is_filled_last_so_placeholders_in_it_survive() {
    let html = document(&page("<p>{{title}} 与 {{unknown}}</p>", Assets::Inline));
    assert!(html.contains("<p>{{title}} 与 {{unknown}}</p>"), "{html}");
}

/// Unknown placeholders are left as-is — a typo in the template should be visible, not silently swallowed
#[test]
fn an_unknown_placeholder_stays_visible() {
    let out = fill("a {{what}} b {{unclosed", &[("known", "1")]);
    assert_eq!(out, "a {{what}} b {{unclosed");
    assert_eq!(fill("{{known}}", &[("known", "1")]), "1");
}

/// Every placeholder must exist in the template — if missing, the page still renders, just with the title or script quietly gone
#[test]
fn the_template_still_has_the_placeholders_the_filler_fills() {
    let template = template();
    for name in [
        "lang_attr",
        "theme_attr",
        "title",
        "icons",
        "meta",
        "styles",
        "scripts",
        "bar",
        "toc",
        "foot",
        "body",
    ] {
        assert!(
            template.contains(&format!("{{{{{name}}}}}")),
            "模板里少了 {{{{{name}}}}}"
        );
    }
}

/// If a page uses `::mermaid` (`class="orionml-mermaid"`), the default `cdn` mode writes
/// mermaid.js's `<script src="…">` into the page; `none` mode does not.
#[test]
fn external_script_cdn_injects_mermaid_when_needed() {
    let page = Page {
        body: "<pre class=\"orionml-mermaid\">graph TD; A-->B;</pre>",
        external_script: ExternalScript::Cdn,
        features: orionml::Features {
            mermaid: true,
            ..orionml::Features::default()
        },
        ..site_page("x")
    };
    let html = document(&page);
    assert!(
        html.contains("cdn.jsdelivr.net/npm/mermaid@10/dist/mermaid.min.js"),
        "{html}"
    );
    assert!(!html.contains("katex"), "{html}");
}

/// If a page uses `::math` (`class="orionml-math"`), the default `cdn` mode writes
/// KaTeX's `<script src="…">` into the page.
#[test]
fn external_script_cdn_injects_katex_when_needed() {
    let page = Page {
        body: "<div class=\"orionml-math math--display\">E=mc^2</div>",
        external_script: ExternalScript::Cdn,
        features: orionml::Features {
            math: true,
            ..orionml::Features::default()
        },
        ..site_page("x")
    };
    let html = document(&page);
    assert!(
        html.contains("cdn.jsdelivr.net/npm/katex@0.16.9/dist/katex.min.js"),
        "{html}"
    );
    // With JS but no CSS, fractions/radicals/spacing lay out incorrectly
    assert!(
        html.contains("cdn.jsdelivr.net/npm/katex@0.16.9/dist/katex.min.css"),
        "{html}"
    );
    assert!(!html.contains("mermaid"), "{html}");
}

/// With `external_script = none`, no script tags are written even if the page has mermaid / math.
#[test]
fn external_script_none_injects_nothing() {
    let page = Page {
        body: "<pre class=\"orionml-mermaid\">graph TD; A-->B;</pre><div class=\"orionml-math\">x</div>",
        external_script: ExternalScript::None,
        features: orionml::Features {
            highlight: true,
            math: true,
            mermaid: true,
        },
        ..site_page("x")
    };
    let html = document(&page);
    assert!(!html.contains("cdn.jsdelivr.net"), "{html}");
}

/// When a page has neither mermaid nor math, `cdn` mode writes no script tags either.
#[test]
fn external_script_cdn_no_diagram_no_script() {
    let page = Page {
        body: "<p>只是普通文本</p>",
        external_script: ExternalScript::Cdn,
        ..site_page("x")
    };
    let html = document(&page);
    assert!(!html.contains("cdn.jsdelivr.net"), "{html}");
}

/// When a page has code blocks (`class="language-…"`), `cdn` mode writes highlight.js
/// along with the github light and dark themes — the themes let the system choose via `media`.
#[test]
fn external_script_cdn_injects_hljs_with_both_themes() {
    let page = Page {
        body: "<pre><code class=\"language-rust\">fn main() {}</code></pre>",
        external_script: ExternalScript::Cdn,
        features: orionml::Features {
            highlight: true,
            ..orionml::Features::default()
        },
        ..site_page("x")
    };
    let html = document(&page);
    assert!(
        html.contains("cdn.jsdelivr.net/gh/highlightjs/cdn-release@11.7.0/build/highlight.min.js"),
        "{html}"
    );
    assert!(
        html.contains("styles/github.min.css"),
        "浅色主题没进来：{html}"
    );
    assert!(
        html.contains("styles/github-dark.min.css"),
        "深色主题没进来：{html}"
    );
    assert!(
        html.contains("media=\"(prefers-color-scheme: light)\"")
            && html.contains("media=\"(prefers-color-scheme: dark)\""),
        "主题要靠 media 让系统挑：{html}"
    );
}

/// A page without code blocks gets neither highlight.js nor theme styles — carrying an extra copy is not worth it.
#[test]
fn no_code_block_no_hljs_nor_theme() {
    let page = Page {
        body: "<p>只是普通文本</p>",
        external_script: ExternalScript::Cdn,
        ..site_page("x")
    };
    let html = document(&page);
    assert!(!html.contains("highlightjs"), "{html}");
    assert!(!html.contains("github"), "{html}");
}

/// The theme comes before user-supplied styles: if `--css` replaces the highlight.js palette with its own,
/// it still has the final say.
#[test]
fn hljs_theme_yields_to_the_users_own_css() {
    let extra = "/* 这是 --css 附的样式 */".to_string();
    let page = Page {
        body: "<pre><code class=\"language-rust\">fn main() {}</code></pre>",
        external_script: ExternalScript::Cdn,
        extra_css: &[extra],
        features: orionml::Features {
            highlight: true,
            ..orionml::Features::default()
        },
        ..site_page("x")
    };
    let html = document(&page);
    let theme = html.find("github.min.css").expect("主题在");
    let user = html.find("--css 附的样式").expect("用户样式也在");
    assert!(theme < user, "主题要排在用户样式之前：\n{html}");
}
