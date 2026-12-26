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
    /// 侧边目录的 HTML；这页没有可链接的标题时是空串。只进站点外壳
    pub(super) sidebar: String,
    pub(super) assets: Vec<orionml::Asset>,
    /// `::css` 收集到的整页样式，交给外壳放进 `<head>`
    pub(super) styles: Vec<String>,
    /// `::js` 收集到的脚本标签，放到正文末尾
    pub(super) scripts: Vec<String>,
    pub(super) wanted: Vec<assets::Wanted>,
    pub(super) absent: Vec<String>,
    /// 正文实际用到的前端特性，供整页外壳决定是否引 CDN
    pub(super) features: orionml::Features,
    /// 正文里的块问题计数，供构建报告汇总
    pub(super) problems: orionml::Problems,
}

/// 读一页正文 → 渲染 → 扫地址，**不写盘**。
///
/// 写盘与记账留在外面串行做：这样多线程只碰解析器与只读数据，资源文件不会
/// 被两页同时写。`Parser` 是 `Send + Sync`，一个解析器可以被所有工作线程共享。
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
    let links = Links::for_page(site.clone(), page, missing.clone());
    let context = RenderContext::new()
        .with_links(&links)
        .with_parser(parser.clone());

    // 站点模式：::css / ::js / ::html js 输出链接，资源随 rendered.assets 返回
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
        "资源扫描"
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

/// 目录页的正文是现成生成的，不读文件
pub(super) fn generated_body(project: &Project, site: &Site, page: &Page) -> PageBody {
    PageBody {
        title: document_title(project, None, page.stem()),
        html: toc_body(site, &project.config.site_name, &page.key),
        // 目录页的正文是一份站点清单，不是「这一页的章节」——没有侧边目录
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

/// 实际用几个线程：`0` = 按 CPU 核数，且不超过页数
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

/// 整页配置：页脚渲染成 HTML、主题色解析成颜色，其余原样交给外壳。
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
        let links = Links::for_footer(site.clone(), page, missing.clone());
        let context = RenderContext::new()
            .with_links(&links)
            .with_parser(parser.clone());
        let tree = parser.parse(&footer_raw);
        let rendered = orionml::render::render_with(&tree, &context);
        if rendered.problems.unknown + rendered.problems.misused > 0 {
            return Err("footer 里有块问题；footer 只支持行内内容".to_string());
        }
        if !rendered.styles.is_empty() || !rendered.scripts.is_empty() {
            return Err("footer 只支持行内内容，不能输出样式或脚本".to_string());
        }
        Some(check_inline(&rendered.html).map_err(|why| format!("footer 只支持行内内容：{why}"))?)
    };
    Ok(page::Chrome {
        name: project.config.site_name.clone(),
        logo: logo.to_string(),
        description: project.config.site_description.clone().unwrap_or_default(),
        repo_url: project.config.repo_url.clone().unwrap_or_default(),
        copyright: footer_raw,
        copyright_html: footer_html,
        // `check()` 已经筛过这个值，这里是把十六进制变成**能算的东西**（字色、
        // 深色那一档都要当场算）。theme_color 总有值（默认 "#2f6fd0"），不存在
        // 缺失的情况，直接解析即可
        theme_color: crate::support::color::Color::parse(&project.config.theme_color),
        nav: nav.to_vec(),
    })
}

/// 页面标题：正文标题优先，没有就用文件名；配置了站点名时补上后缀。
pub(super) fn document_title(project: &Project, title: Option<&str>, fallback: &str) -> String {
    let title = title.unwrap_or(fallback);
    match project.title_suffix() {
        Some(site) => format!("{title} —— {site}"),
        None => title.to_string(),
    }
}

/// 检查一段已经渲染好的 HTML 能否放进行内位置。
///
/// OrionML 的块级内容会产出 `<p>`、`<div>`、`<aside>` 等块级标签；footer 只允许
/// 行内内容，因此这里拒绝明显是块级的输出，并剥掉单个 `<p>…</p>` 外壳（一段
/// 普通文字在 OrionML 里也会被包成一个 `<p>`，放进 `<span>` 里之前去掉它）。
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
        return Err(format!("包含块级标签 {tag}"));
    }
    Ok(candidate.trim().to_string())
}
