//! 项目模板页目录的加载。
//!
//! 标准库模板在 `orionml` 库里，默认的 `Parser` 已经带上；这里只负责把项目的
//! `templates/` 叠到它上面。目录里的 `*.orionml` 就是模板页，键按
//! [`orionml::template::pages::page_key`] 归一（小写、去空白、剥 `template:` 前缀）。

use std::collections::HashSet;
use std::path::Path;

use orionml::template::pages::{MemoryTemplates, TemplatePages, page_key};

/// 模板页文件的后缀。目录里带这个后缀的才是模板页，别的文件一律不认。
pub const TEMPLATE_SUFFIX: &str = "orionml";

/// 把一个目录读成模板页表：`<目录>/<名字>.orionml` 就是那一页。
///
/// 返回 `Err` 的那一句是给人看的（哪个文件读不了、哪两个名字撞了），因为
/// 读了一半的模板页表只会让 `::那个名字` 报「未知块」，而真正的毛病在文件系统那边。
pub fn template_pages(dir: &Path) -> Result<TemplatePages, String> {
    let entries = std::fs::read_dir(dir)
        .map_err(|error| format!("读不了模板页目录 {}：{error}", dir.display()))?;

    // 目录里有什么顺序是不定的，排序一下 —— 输出稳定了，diff 才说得上话
    let mut paths: Vec<_> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == TEMPLATE_SUFFIX))
        .collect();
    paths.sort();

    let mut pages = MemoryTemplates::new();
    let mut seen: HashSet<String> = HashSet::new();
    for path in paths {
        // 与站点扫描同一条规矩：不跟符号链接。模板页是项目的一部分，
        // 一条指向 `~/.ssh` 的链接不该因为一次 `build` 被读进产物。
        let meta = std::fs::symlink_metadata(&path)
            .map_err(|error| format!("读不了模板页 {}：{error}", path.display()))?;
        if !meta.file_type().is_file() {
            continue;
        }

        let Some(stem) = path
            .file_stem()
            .map(|name| name.to_string_lossy().into_owned())
        else {
            continue;
        };
        let Some(key) = page_key(&stem) else {
            return Err(format!("模板页名字不合法：{}", path.display()));
        };
        let text = crate::support::limits::read_text(&path)?;
        // 大小写只差一点的两份文件不能静悄悄互相覆盖。
        if !seen.insert(key.clone()) {
            return Err(format!(
                "模板页名字重复：`{key}` 有多份（大小写不敏感，最后读到 {}）",
                path.display()
            ));
        }
        pages.insert(&key, text);
    }

    tracing::debug!(dir = %dir.display(), pages = seen.len(), "模板页目录已读入");

    Ok(pages.into_pages())
}
