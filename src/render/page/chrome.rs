use crate::support::color::Color;

use super::text::escape;
use super::{Canonical, Chrome, NavLink};

/// The small tab icon. If absent, there is no line at all — the browser draws one itself
pub(super) fn icons(favicon: Option<&str>) -> String {
    let Some(href) = favicon else {
        return String::new();
    };
    format!("<link rel=\"icon\" href=\"{}\">", escape(href))
}

/// The two `<head>` items about "who this page is". **Whichever is not configured is omitted**
///
/// An empty `content=""` and a canonical pointing to `/` are both **harmful**: the former
/// makes search engines use an empty line as the summary, and the latter tells them "the
/// whole site has only one page". So the rule is "write it only when present", not "write an empty one".
pub(super) fn meta(chrome: &Chrome, canonical: &Canonical) -> String {
    let mut lines = Vec::new();
    let description = chrome.description.trim();
    if !description.is_empty() {
        lines.push(format!(
            "<meta name=\"description\" content=\"{}\">",
            escape(description)
        ));
    }
    if let Some(color) = chrome.theme_color {
        // Browsers use it to tint the address bar (especially noticeable on mobile). Light and dark versions use the same algorithm as the top bar background
        lines.push(format!(
            "<meta name=\"theme-color\" content=\"{}\">",
            color.css()
        ));
        lines.push(format!(
            "<meta name=\"theme-color\" media=\"(prefers-color-scheme: dark)\" content=\"{}\">",
            color.darkened().css()
        ));
    }
    if let Some(url) = canonical.url() {
        lines.push(format!(
            "<link rel=\"canonical\" href=\"{}\">",
            escape(&url)
        ));
    }
    lines.join("\n")
}

/// The theme-color override layers: write the top bar background and the text on it into `:root`.
///
/// **The four layers match the palette in `orionml.css` exactly** (default, system-following
/// dark, pinned light, pinned dark) — miss one layer and a page falls back to default blue:
/// `:root[data-orionml-theme='light']` has higher specificity than `:root`, so a page pinned
/// to light would pick the default value back up.
///
/// The text color is computed at **build time** from relative luminance (near-black on light
/// backgrounds, white on dark ones), and the dark variant is the same color mixed one step
/// toward black — neither can wait for the browser to compute them, since CSS has no reliable
/// luminance function.
pub(super) fn bar_color_style(color: Option<Color>) -> String {
    let Some(color) = color else {
        // If not configured, this block is absent: the palette in `orionml.css` provides defaults for those two variables
        return String::new();
    };
    let dark = color.darkened();
    let (fg, dark_fg) = (color.on_color().css(), dark.on_color().css());
    let (light, dark) = (color.css(), dark.css());
    format!(
        "<style>\n\
         :root {{ --orionml-bar-bg: {light}; --orionml-bar-fg: {fg}; }}\n\
         @media (prefers-color-scheme: dark) {{\n  \
         :root {{ --orionml-bar-bg: {dark}; --orionml-bar-fg: {dark_fg}; }}\n\
         }}\n\
         :root[data-orionml-theme='light'] {{ --orionml-bar-bg: {light}; --orionml-bar-fg: {fg}; }}\n\
         :root[data-orionml-theme='dark'] {{ --orionml-bar-bg: {dark}; --orionml-bar-fg: {dark_fg}; }}\n\
         </style>"
    )
}

/// The top bar. **If the site name is empty and there is no navigation and no theme toggle,
/// there is no top bar** — the criterion is content, not "which kind of asset is used", so
/// the `render --full` path does not need to know it is "not a site".
///
/// When `theme_system` is true, a theme toggle is added at the right end of the top bar. It
/// only appears when the site delegates its theme to the system: sites pinned to `light` /
/// `dark` have nothing to toggle, and a button there would only make people think it is broken.
pub(super) fn top_bar(chrome: &Chrome, theme_system: bool) -> String {
    let name = chrome.name.trim();
    let has_nav = !chrome.nav.is_empty();
    if name.is_empty() && !has_nav && !theme_system {
        return String::new();
    }
    let mut inner = String::new();
    let mut actions = String::new();
    if !name.is_empty() {
        // **Group the logo and site name together** (`.orionml-bar__brand`): when flex aligns
        // by baseline, an image and a line of text must sit on the same baseline to line up —
        // as two flex items, the image would need its own `align-self`, and that offset depends
        // on the font size and image size, so changing styles would require coming back here
        let logo = chrome.logo.trim();
        let mut brand = String::new();
        if !logo.is_empty() {
            // Leave `alt` empty: the site name is right next to it, and the image is **decorative** — a screen reader reading "icon" would say the same thing twice
            brand.push_str(&format!(
                "<img class=\"orionml-bar__logo\" src=\"{}\" alt=\"\">",
                escape(logo)
            ));
        }
        brand.push_str(&format!(
            "<span class=\"orionml-bar__title\">{}</span>",
            escape(name)
        ));
        inner.push_str(&format!(
            "<span class=\"orionml-bar__brand\">{brand}</span>"
        ));
        let description = chrome.description.trim();
        if !description.is_empty() {
            inner.push_str(&format!(
                "\n<span class=\"orionml-bar__desc\">{}</span>",
                escape(description)
            ));
        }
        // Repository link: only http/https protocols are accepted — a `javascript:` in the config could execute code on click
        if let Some(url) = web_url(chrome.repo_url.trim()) {
            actions.push_str(&format!(
                "<a class=\"orionml-bar__repo\" href=\"{}\" rel=\"noopener\">Repo</a>",
                escape(url)
            ));
        }
    }
    if theme_system {
        // The right end of the top bar is **one group** of actions: it makes room for the
        // theme toggle and lets the repository link share a right-aligned slot with it.
        // Without a repository link, the toggle can still be pushed to the right.
        actions.push_str(theme_toggle());
    }
    if !actions.is_empty() {
        inner.push_str(&format!(
            "\n<span class=\"orionml-bar__actions\">{actions}</span>"
        ));
    }
    let top = if inner.is_empty() {
        String::new()
    } else {
        format!("<div class=\"orionml-bar__inner\">\n{inner}\n</div>\n")
    };
    // The navigation row: below the top bar, where mkdocs-material puts its tabs
    let nav = nav_bar(chrome);
    if top.is_empty() && nav.is_empty() {
        return String::new();
    }
    format!("<div class=\"orionml-bar\">\n{top}{nav}</div>")
}

/// The theme toggle at the right end of the top bar. **Generated only when the site theme is
/// `system`** (decided by the caller).
///
/// Neither icon has text: the sun/moon are drawn with CSS `mask`, and their color follows
/// `currentColor`; screen readers read `aria-label`. The button itself has no behavior — the
/// click logic lives in `orionml.js`, so without scripts it at least does not pretend to toggle.
fn theme_toggle() -> &'static str {
    "<button class=\"orionml-theme-toggle\" type=\"button\" data-orionml-theme-toggle \
     aria-label=\"Toggle light/dark theme\" title=\"Toggle light/dark theme\">\
     <span class=\"orionml-theme-toggle__sun\" aria-hidden=\"true\"></span>\
     <span class=\"orionml-theme-toggle__moon\" aria-hidden=\"true\"></span>\
     </button>"
}

/// The navigation bar: a top-level `ul`, links for leaves, and native `<details>` dropdowns
/// for items with children.
///
/// No custom `div` + JS: `<details>` provides open/close, keyboard, and screen-reader
/// semantics out of the box, and works with JS disabled. The current page only adds
/// `aria-current="page"` — that answers the screen reader's "you are here" and **carries no
/// styling**, so `site.css` has no `.orionml-nav__link--active` rule either.
///
/// Parent items are not links: when an item has both a page and children, `nav_for` has
/// already added an "Overview" entry at the start of its children.
pub(super) fn nav_bar(chrome: &Chrome) -> String {
    if chrome.nav.is_empty() {
        return String::new();
    }
    let mut items = String::new();
    for item in &chrome.nav {
        nav_item(item, &mut items);
    }
    format!(
        "<nav class=\"orionml-nav\" aria-label=\"Main navigation\">\n<div class=\"orionml-nav__inner\">\n<ul class=\"orionml-nav__list\">\n{items}</ul>\n</div>\n</nav>"
    )
}

fn nav_item(item: &NavLink, out: &mut String) {
    if item.children.is_empty() {
        out.push_str(&format!(
            "<li class=\"orionml-nav__item\"><a class=\"orionml-nav__link\" href=\"{}\"{}>{}</a></li>\n",
            escape(&item.href),
            if item.active {
                " aria-current=\"page\""
            } else {
                ""
            },
            escape(&item.label),
        ));
        return;
    }

    let mut children = String::new();
    for child in &item.children {
        nav_item(child, &mut children);
    }
    out.push_str(&format!(
        "<li class=\"orionml-nav__item orionml-nav__item--menu\">\
         <details class=\"orionml-nav__details\">\
         <summary class=\"orionml-nav__link orionml-nav__summary\">{}<span class=\"orionml-nav__chevron\" aria-hidden=\"true\"></span></summary>\
         <ul class=\"orionml-nav__menu\">\n{children}</ul>\
         </details>\
         </li>\n",
        escape(&item.label),
    ));
}

/// The "generated by oriondocs" credit at the right end of the bottom bar, where oriondocs links to the generator repository
const MADE_BY: &str = "<span class=\"orionml-foot__made\">Generated by <a href=\"https://github.com/UntilMarsAgain/oriondocs\" rel=\"noopener\">oriondocs</a></span>";

/// The bottom bar. **No copyright means no bottom bar** — the same rule as mkdocs:
/// there is no need to show an empty line.
///
/// When `copyright_html` is present, output that already-parsed HTML directly (so `footer`
/// can use orionml syntax such as `::note`, `[[internal links]]`, `**bold**`), otherwise
/// fall back to the raw `copyright` field (HTML-escaped only, treated as plain text).
pub(super) fn bottom_bar(chrome: &Chrome) -> String {
    if let Some(html) = &chrome.copyright_html {
        return format!(
            "<div class=\"orionml-foot\">\n<div class=\"orionml-foot__inner\">\n\
             <span class=\"orionml-foot__text\">{html}</span>\n\
             {MADE_BY}\n</div>\n</div>"
        );
    }
    let text = chrome.copyright.trim();
    if text.is_empty() {
        return String::new();
    }
    format!(
        "<div class=\"orionml-foot\">\n<div class=\"orionml-foot__inner\">\n\
         <span class=\"orionml-foot__text\">{}</span>\n\
         {MADE_BY}\n</div>\n</div>",
        escape(text)
    )
}

/// Accept only protocols that can open a web page (`javascript:` and the like must not get into `href`)
pub(super) fn web_url(value: &str) -> Option<&str> {
    let lowered = value.to_ascii_lowercase();
    (lowered.starts_with("http://") || lowered.starts_with("https://")).then_some(value)
}
