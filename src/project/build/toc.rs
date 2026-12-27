//! The site-mode sidebar table of contents.
//!
//! Headings are not scanned here: OrionML collects them into
//! `Rendered.outline` according to the final HTML during rendering, so anchor
//! deduplication, nested unfolding, and headings inside `::each` / `::rows` are
//! already accounted for. This module only does two things: filter for `h2` /
//! `h3`, and assemble two structures.
//!
//! `h1` is not included: the first line of a site page body is usually `# Page
//! title`, which is already in `<title>` and at the top of the article — adding
//! it to the TOC would just say the same thing twice. A page with only an `h1`
//! therefore has no sidebar TOC — that heading is "what this page is called",
//! not "how many sections this page has".
//!
//! All links are `#anchor` links: in-page jumps that never go through the site
//! root, so they work regardless of what subpath the site is hosted under or
//! whether `site_url` is configured.
//!
//! ## Why two structures
//!
//! On wide screens there is a persistent `<aside>` column; on narrow screens it
//! collapses into `<details>`/`<summary>`. CSS switches between the two at the
//! same breakpoint, **without relying on JS** — `details` is clickable on its
//! own and works with scripts disabled. The same links therefore appear twice,
//! but only one copy has a `display` other than `none` at any time: screen
//! readers and the Tab key only encounter the active one.

use orionml::Heading;

use crate::render::page::escape;

/// Page outline → sidebar TOC HTML. Returns an empty string when there is no linkable heading — an empty TOC should not take up space.
pub(super) fn sidebar(outline: &[Heading]) -> String {
    let entries: Vec<&Heading> = outline
        .iter()
        .filter(|heading| matches!(heading.level, 2 | 3))
        .filter(|heading| {
            heading
                .id
                .as_deref()
                .is_some_and(|id| !id.trim().is_empty())
        })
        .filter(|heading| !heading.text.trim().is_empty())
        .collect();
    if entries.is_empty() {
        return String::new();
    }

    let list = list(&entries);
    // The wide-screen column and the narrow-screen collapsible entry are each their own structure.
    // CSS switches both at the same breakpoint, so they work at either width without JS.
    format!(
        "<aside class=\"orionml-toc orionml-toc--wide\">\n\
         <nav class=\"orionml-toc__nav\" aria-label=\"On this page\">\n\
         {list}\n\
         </nav>\n\
         </aside>\n\
         <details class=\"orionml-toc orionml-toc--narrow\">\n\
         <summary class=\"orionml-toc__summary\">On this page</summary>\n\
         <nav class=\"orionml-toc__nav\" aria-label=\"On this page\">\n\
         {list}\n\
         </nav>\n\
         </details>"
    )
}

/// A single list. Both the wide and narrow copies use it, so their contents never diverge.
fn list(entries: &[&Heading]) -> String {
    let mut items = String::new();
    for heading in entries {
        let id = heading.id.as_deref().unwrap_or_default();
        let label = heading
            .text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        items.push_str(&format!(
            "<li class=\"orionml-toc__item orionml-toc__item--h{}\"><a href=\"#{}\">{}</a></li>\n",
            heading.level,
            escape(id),
            escape(&label),
        ));
    }
    format!("<ol class=\"orionml-toc__list\">\n{items}</ol>")
}

#[cfg(test)]
mod tests {
    use orionml::Heading;

    use super::sidebar;

    fn heading(level: u8, id: &str, text: &str) -> Heading {
        Heading {
            level,
            text: text.to_string(),
            id: Some(id.to_string()),
        }
    }

    /// Only h2/h3 are collected, with links using the outline's anchors; h1 is the page title and is not included in the TOC.
    #[test]
    fn the_sidebar_lists_h2_and_h3_with_their_anchors() {
        let outline = vec![
            heading(1, "页面标题", "页面标题"),
            heading(2, "安装", "安装"),
            heading(3, "细节", "细节 a&b"),
        ];
        let html = sidebar(&outline);
        assert!(html.contains(r##"<a href="#安装">安装</a>"##), "{html}");
        assert!(
            html.contains(r##"<a href="#细节">细节 a&amp;b</a>"##),
            "{html}"
        );
        assert!(
            !html.contains("页面标题"),
            "h1 是页标题，不该再进目录：{html}"
        );
        // A wide column plus a narrow collapsible entry: both structures are present
        assert!(
            html.contains(r#"<aside class="orionml-toc orionml-toc--wide">"#),
            "{html}"
        );
        assert!(
            html.contains(r#"<details class="orionml-toc orionml-toc--narrow">"#),
            "{html}"
        );
        assert!(
            html.contains(r#"<summary class="orionml-toc__summary">On this page</summary>"#),
            "{html}"
        );
        // Each level has its own class (indentation relies on it)
        assert!(html.contains("orionml-toc__item--h2"), "{html}");
        assert!(html.contains("orionml-toc__item--h3"), "{html}");
    }

    /// No section headings, no anchor, or empty text should never leave an empty box.
    #[test]
    fn a_page_without_usable_headings_gets_no_sidebar() {
        assert!(sidebar(&[]).is_empty());
        assert!(
            sidebar(&[heading(1, "页", "页")]).is_empty(),
            "h1 是页标题，不是章节"
        );
        assert!(
            sidebar(&[Heading {
                level: 2,
                text: "没有锚点".to_string(),
                id: None,
            }])
            .is_empty(),
            "没有 id 就没有能跳过去的目标"
        );
        assert!(
            sidebar(&[Heading {
                level: 2,
                text: "   ".to_string(),
                id: Some("空".to_string()),
            }])
            .is_empty()
        );
    }

    /// Anchors and text are attribute-escaped; raw text from the outline is not trusted.
    #[test]
    fn the_sidebar_escapes_the_anchor_and_the_label() {
        let html = sidebar(&[heading(2, "A&B", "标题 \"引号\"")]);
        assert!(html.contains(r##"href="#A&amp;B""##), "{html}");
        assert!(html.contains("标题 &quot;引号&quot;"), "{html}");
    }
}
