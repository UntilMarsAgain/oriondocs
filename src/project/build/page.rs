use std::path::Path;
use std::sync::{Arc, Mutex};

use crate::project::assets;

use crate::project::Project;
use crate::project::site::{Links, Missing, Page, Site};
use crate::render::page;
use crate::render::page::NavLink;
use orionml::Parser;
use orionml::render::RenderContext;
use tracing::debug;

use super::nav::toc_body;
use super::toc;

pub(super) struct PageBody {
    pub(super) title: String,
    pub(super) html: String,
    /// HTML for the sidebar table of contents; an empty string when this page has no linkable headings. Only goes into the site chrome
    pub(super) sidebar: String,
    pub(super) assets: Vec<orionml::Asset>,
    /// Whole-page styles collected by `::css`, handed to the chrome to put in `<head>`
    pub(super) styles: Vec<String>,
    /// Script tags collected by `::js`, placed at the end of the body
    pub(super) scripts: Vec<String>,
    pub(super) wanted: Vec<assets::Wanted>,
    pub(super) absent: Vec<String>,
    /// Frontend features actually used by the body, so the page chrome can decide whether to pull in the CDN
    pub(super) features: orionml::Features,
    /// Block-problem counts from the body, aggregated by the build report
    pub(super) problems: orionml::Problems,
}

/// Read a page's body → render → scan URLs, **without writing to disk**.
///
/// Writing to disk and bookkeeping are left outside to run serially: that way
/// multiple threads only touch the parser and read-only data, and asset files
/// aren't written by two pages at once. `Parser` is `Send + Sync`, so a single
/// parser can be shared by all worker threads.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_page(
    project: &Project,
    site: &Arc<Site>,
    pages_dir: &Path,
    site_dir: &Path,
    parser: &Parser,
    missing: &Arc<Mutex<Vec<Missing>>>,
    page: &Page,
    assets_prefix: &str,
) -> Result<PageBody, String> {
    let source = crate::support::limits::read_text(&page.source)?;
    let links = Links::for_page(site.clone(), page, missing.clone())
        .with_interwiki(Arc::new(project.config.interwiki.clone()));
    let context = RenderContext::new()
        .with_links(&links)
        .with_parser(parser.clone());

    // Site mode: ::css / ::js / ::html js output links, and assets are returned in rendered.assets
    let tree = parser.parse(&source);
    let rendered = orionml::render::render_with_assets(&tree, &context, assets_prefix);
    let scan = assets::scan(
        &rendered.html,
        &assets::Context {
            page_dir: page.source.parent().unwrap_or(pages_dir),
            pages_dir,
            assets_dir: &site_dir.join(page::ASSET_DIR),
            assets_prefix,
        },
    )?;
    debug!(
        page = %page.key,
        wanted = scan.wanted.len(),
        missing = scan.missing.len(),
        "asset scan"
    );
    Ok(PageBody {
        title: document_title(project, rendered.title(), page.stem()),
        sidebar: toc::sidebar(&rendered.outline),
        html: scan.html,
        assets: rendered.assets,
        styles: rendered.styles,
        scripts: rendered.scripts,
        wanted: scan.wanted,
        absent: scan
            .missing
            .iter()
            .map(|value| format!("{} → {value}", page.key))
            .collect(),
        features: rendered.features,
        problems: rendered.problems,
    })
}

/// The table-of-contents page's body is generated on the fly, not read from a file
pub(super) fn generated_body(project: &Project, site: &Site, page: &Page) -> PageBody {
    PageBody {
        title: document_title(project, None, page.stem()),
        html: toc_body(site, &project.config.site_name, &page.key),
        // The table-of-contents body is a list of the site, not "this page's sections" — so no sidebar
        sidebar: String::new(),
        assets: Vec::new(),
        styles: Vec::new(),
        scripts: Vec::new(),
        wanted: Vec::new(),
        absent: Vec::new(),
        features: orionml::Features::default(),
        problems: orionml::Problems::default(),
    }
}

/// How many threads are actually used: `0` = based on CPU core count, capped at the number of pages
pub(super) fn effective_jobs(requested: usize, pages: usize) -> usize {
    let requested = if requested == 0 {
        std::thread::available_parallelism()
            .map(|count| count.get())
            .unwrap_or(1)
    } else {
        requested
    };
    requested.min(pages).max(1)
}

/// Whole-page configuration: the footer is rendered to HTML, the theme color is parsed into a color, and the rest is passed through to the chrome as-is.
pub(super) fn chrome(
    project: &Project,
    parser: &Parser,
    nav: &[NavLink],
    logo: &str,
    site: &Arc<Site>,
    missing: &Arc<Mutex<Vec<Missing>>>,
    page: &Page,
) -> Result<page::Chrome, String> {
    let footer_raw = project.config.footer.clone().unwrap_or_default();
    let footer_html = if footer_raw.trim().is_empty() {
        None
    } else {
        let links = Links::for_footer(site.clone(), page, missing.clone())
            .with_interwiki(Arc::new(project.config.interwiki.clone()));
        let context = RenderContext::new()
            .with_links(&links)
            .with_parser(parser.clone());
        let tree = parser.parse(&footer_raw);
        let rendered = orionml::render::render_with(&tree, &context);
        if rendered.problems.unknown + rendered.problems.misused > 0 {
            return Err(
                "footer has block problems; footer only supports inline content".to_string(),
            );
        }
        if !rendered.styles.is_empty() || !rendered.scripts.is_empty() {
            return Err(
                "footer only supports inline content and cannot output styles or scripts"
                    .to_string(),
            );
        }
        Some(
            check_inline(&rendered.html)
                .map_err(|why| format!("footer only supports inline content: {why}"))?,
        )
    };
    Ok(page::Chrome {
        name: project.config.site_name.clone(),
        logo: logo.to_string(),
        description: project.config.site_description.clone().unwrap_or_default(),
        repo_url: project.config.repo_url.clone().unwrap_or_default(),
        copyright: footer_raw,
        copyright_html: footer_html,
        // `check()` has already validated this value; here we turn the hex into
        // **something computable** (both text color and the dark variant are
        // computed on the spot). theme_color always has a value (default
        // "#2f6fd0"), so it can never be missing and parsing directly is fine
        theme_color: crate::support::color::Color::parse(&project.config.theme_color),
        nav: nav.to_vec(),
    })
}

/// Page title: prefer the body title, falling back to the file name; append a suffix when a site name is configured.
pub(super) fn document_title(project: &Project, title: Option<&str>, fallback: &str) -> String {
    let title = title.unwrap_or(fallback);
    match project.title_suffix() {
        Some(site) => format!("{title} —— {site}"),
        None => title.to_string(),
    }
}

/// Check whether a rendered HTML fragment can go in an inline position.
///
/// OrionML block content produces block tags such as `<p>`, `<div>`, and
/// `<aside>`; the footer only allows inline content, so this rejects output
/// that is clearly block-level and strips a single `<p>…</p>` wrapper (a plain
/// paragraph in OrionML is also wrapped in a `<p>`, so remove it before placing
/// the content inside a `<span>`).
fn check_inline(html: &str) -> Result<String, String> {
    let trimmed = html.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let inner = if trimmed.starts_with("<p>") && trimmed.ends_with("</p>") {
        let body = &trimmed[3..trimmed.len() - 4];
        if !body.contains("<p>") && !body.contains("</p>") {
            Some(body)
        } else {
            None
        }
    } else {
        None
    };
    let candidate = inner.unwrap_or(trimmed);
    const BLOCK_TAGS: [&str; 22] = [
        "<div",
        "<p>",
        "</p>",
        "<h1",
        "<h2",
        "<h3",
        "<h4",
        "<h5",
        "<h6",
        "<ul",
        "<ol",
        "<li",
        "<table",
        "<pre",
        "<blockquote",
        "<aside",
        "<section",
        "<article",
        "<nav",
        "<details",
        "<figure",
        "<hr",
    ];
    let lower = candidate.to_ascii_lowercase();
    if let Some(tag) = BLOCK_TAGS.iter().find(|tag| lower.contains(**tag)) {
        return Err(format!("contains block-level tag {tag}"));
    }
    Ok(candidate.trim().to_string())
}
