use std::path::PathBuf;

use tracing::{info, warn};

use crate::project::shown;

#[derive(Debug, Default, Clone)]
pub(super) struct Broken {
    /// Number of blocks whose name is not registered
    pub(super) unknown: usize,
    /// Number of blocks that are known but used incorrectly
    pub(super) misused: usize,
    /// Pages with problems (keys)
    pub(super) pages: Vec<String>,
}

/// The result of one `build` run — both the report and the "rebuilt" line in `serve` read it
#[derive(Debug, Default)]
pub struct Built {
    /// Where the output went
    pub site_dir: PathBuf,
    /// Number of pages
    pub pages: usize,
    /// Number of resources placed in `assets/`
    pub resources: usize,
    /// Red links (`[[target]]` not resolving to a page in the site)
    pub links: Vec<String>,
    /// Pages with block problems (unregistered name / used incorrectly)
    pub broken: Vec<String>,
    /// **How many of each** block problem are in those pages: unregistered names and misused arguments.
    ///
    /// The report must distinguish them — "unknown name" and "correct name, wrong
    /// usage" are two different things, and the fix for each is completely different
    pub broken_unknown: usize,
    pub broken_misused: usize,
    /// Files referenced by the body but missing from `pages/`
    pub absent: Vec<String>,
    /// Pages that collide on the same key
    pub duplicates: Vec<String>,
    /// Files under `pages/` that are not referenced
    pub idle: Vec<String>,
}

impl Built {
    /// Whether there are any problems (`--strict` checks this)
    pub fn has_problems(&self) -> bool {
        !(self.links.is_empty() && self.broken.is_empty() && self.absent.is_empty())
    }

    /// "N pages, M resources" — used by both the report and the `serve` line
    pub fn summary(&self) -> String {
        format!("{} 页，{} 个资源", self.pages, self.resources)
    }
}

impl Broken {
    pub(super) fn add(&mut self, page: &crate::project::site::Page, problems: orionml::Problems) {
        // Counting happens at the library's render site: problem-box class names
        // occurring in fenced code or body text don't count, and problems in
        // nested renders are not missed
        if problems.unknown == 0 && problems.misused == 0 {
            return;
        }
        self.unknown += problems.unknown;
        self.misused += problems.misused;
        self.pages.push(page.key.clone());
    }
}

/// Reports always go to **standard error** — as with the other subcommands, stdout is reserved for the actual output.
///
/// Read-only over [`Built`]: it already holds everything to report, and `serve` reuses the same struct on rebuild.
pub fn report(built: &Built) {
    info!("站点建在 {}（{}）", shown(&built.site_dir), built.summary());
    if built.pages == 0 {
        warn!("正文目录里还没有页面 —— `oriondocs new 甲` 建一页试试");
    }

    if !built.links.is_empty() {
        warn!(
            "红链 {} 条（站内没有这样的页）：\n  {}",
            built.links.len(),
            built.links.join("\n  ")
        );
    }

    if !built.broken.is_empty() {
        warn!(
            "块有问题 {} 个（名字没注册 {} 个、参数用错 {} 个），在这些页：\n  {}",
            built.broken_unknown + built.broken_misused,
            built.broken_unknown,
            built.broken_misused,
            built.broken.join("\n  ")
        );
    }

    if !built.absent.is_empty() {
        warn!(
            "正文引了这些文件，而 pages/ 里没有：\n  {}",
            built.absent.join("\n  ")
        );
    }

    if !built.duplicates.is_empty() {
        warn!(
            "这几页撞了同一个键，只渲染了先排到的那一份：{}",
            built.duplicates.join("、")
        );
    }

    if !built.idle.is_empty() {
        info!(
            "pages/ 下这些文件没被任何一页引用，没有进站点：{}",
            built.idle.join("、")
        );
    }

    if !built.has_problems() {
        info!("没有红链，也没有块问题。");
    }
}
