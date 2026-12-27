use crate::project::config::NavEntry;
use crate::project::site::{Site, href, normalize};
use crate::render::page;
use crate::render::page::NavLink;

/// A resolved navigation item. An empty `target` means it's just a group; when it has
/// `children` it renders as a dropdown menu, and the parent's own page entry is provided
/// by an "Overview" child added automatically by the rendering layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ResolvedNav {
    pub label: String,
    pub target: Option<String>,
    pub overview: Option<String>,
    pub children: Vec<ResolvedNav>,
}

/// Resolve the navigation: configured entries + the automatically added contents button,
/// with addresses resolved against the site **relative to this page**.
///
/// Navigation is "site-level" (the same across pages); only "which item is the current
/// page" varies per page — so here we first resolve a tree of "key → target page key",
/// and later, when rendering a page, attach relative addresses and the current item
/// (see [`nav_for`]).
///
/// Unresolvable entries **return an error** rather than being reported as broken links:
/// navigation is hand-written config, so a typo should be caught immediately instead of
/// silently dropping an item from the whole site's navigation.
pub(super) fn resolve_nav(
    configured: &[NavEntry],
    toc_key: &str,
    site: &Site,
) -> Result<Vec<ResolvedNav>, String> {
    let mut out: Vec<ResolvedNav> = Vec::new();
    for entry in configured {
        out.push(resolve_entry(entry, site)?);
    }

    // Table-of-contents page: automatically append a button for the generated page at
    // the end of the navigation, unless the author already references it at any level
    if !toc_key.is_empty() && !contains_target(&out, toc_key) {
        out.push(ResolvedNav {
            label: toc_key.to_string(),
            target: Some(toc_key.to_string()),
            overview: None,
            children: Vec::new(),
        });
    }

    Ok(out)
}

fn resolve_entry(entry: &NavEntry, site: &Site) -> Result<ResolvedNav, String> {
    match entry {
        NavEntry::SameName(label) => {
            // String: the display text is the "page name", resolved using the [[name]] rules
            let target = resolve_target(label, site).ok_or_else(|| {
                format!(
                    "no such page for \"{label}\" in nav — specify it as `{{ \"{label}\" = \"page-key\" }}`"
                )
            })?;
            Ok(ResolvedNav {
                label: label.trim().to_string(),
                target: Some(target),
                overview: None,
                children: Vec::new(),
            })
        }
        NavEntry::Named(map) => {
            let (label, key) = map
                .iter()
                .next()
                .expect("checked to have exactly one entry");
            let target = resolve_key(label, key, site)?;
            Ok(ResolvedNav {
                label: label.trim().to_string(),
                target: Some(target),
                overview: None,
                children: Vec::new(),
            })
        }
        NavEntry::Node(node) => {
            let mut children = Vec::new();
            for child in &node.children {
                children.push(resolve_entry(child, site)?);
            }
            let target = match node.page.as_deref().map(str::trim) {
                Some("") => {
                    return Err(format!("page for {:?} in nav is empty", node.label));
                }
                Some(key) => Some(resolve_key(&node.label, key, site)?),
                None => None,
            };
            if target.is_none() && children.is_empty() {
                return Err(format!(
                    "{:?} in nav has neither page nor children — it will not point to any page",
                    node.label
                ));
            }
            let overview = node
                .overview
                .as_deref()
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_string);
            Ok(ResolvedNav {
                label: node.label.trim().to_string(),
                target,
                overview,
                children,
            })
        }
    }
}

/// Resolve a page key from config into a page key that actually exists in the site.
/// Errors include the display label for easy locating.
fn resolve_key(label: &str, key: &str, site: &Site) -> Result<String, String> {
    let target = normalize(key)
        .ok_or_else(|| format!("{label:?} → {key:?} in nav is not a valid site page key"))?;
    crate::project::site::check_key(&target)?;
    let page = site
        .by_key(&target)
        .ok_or_else(|| format!("no such page for {label:?} → {key:?} in nav"))?;
    Ok(page.key.clone())
}

/// Find a page using the [[name]] rules: by key, or by the unique page with that name
/// across the site. Returns `None` if unrecognized (leave erroring to [`resolve_nav`]).
pub(super) fn resolve_target(label: &str, site: &Site) -> Option<String> {
    let key = normalize(label)?;
    if let Some(page) = site.by_key(&key) {
        return Some(page.key.clone());
    }
    let candidates = site.by_stem(&key);
    match candidates.as_slice() {
        [page] => Some(page.key.clone()),
        _ => None,
    }
}

/// Whether the table-of-contents page already appears at any level of the tree, to avoid
/// duplicating the automatic contents button.
fn contains_target(list: &[ResolvedNav], key: &str) -> bool {
    list.iter()
        .any(|item| item.target.as_deref() == Some(key) || contains_target(&item.children, key))
}

/// Navigation for one page: attach relative addresses and the current item to the
/// "site-level" navigation tree.
/// `from` is the current page's key (used to compute relative addresses).
///
/// A parent with children renders as a dropdown title with no link of its own; if it also
/// has a `target`, an "Overview" child is prepended (renamable via `overview`), otherwise
/// the parent page would disappear from the navigation.
pub(super) fn nav_for(list: &[ResolvedNav], from: &str, home: &str) -> Vec<NavLink> {
    list.iter().map(|item| nav_link(item, from, home)).collect()
}

fn nav_link(item: &ResolvedNav, from: &str, home: &str) -> NavLink {
    let children: Vec<NavLink> = item
        .children
        .iter()
        .map(|child| nav_link(child, from, home))
        .collect();
    let active = item.target.as_deref() == Some(from);

    if children.is_empty() {
        return NavLink {
            label: item.label.clone(),
            href: item
                .target
                .as_ref()
                .map(|target| href(from, target, home))
                .unwrap_or_default(),
            active,
            children,
        };
    }

    let mut children = children;
    if let Some(target) = &item.target {
        let target_href = href(from, target, home);
        if !contains_href(&children, &target_href) {
            let label = item
                .overview
                .as_deref()
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .unwrap_or("Overview")
                .to_string();
            children.insert(
                0,
                NavLink {
                    label,
                    href: target_href,
                    active,
                    children: Vec::new(),
                },
            );
        }
    }

    NavLink {
        label: item.label.clone(),
        href: String::new(),
        active: false,
        children,
    }
}

fn contains_href(list: &[NavLink], href: &str) -> bool {
    list.iter()
        .any(|link| link.href == href || contains_href(&link.children, href))
}

/// Body of the table-of-contents page: one link for every page in the site, annotated
/// with its key.
/// The home page shows the site name (or "Home" if there is none); other pages show the
/// page name.
pub(super) fn toc_body(site: &Site, site_name: &str, toc_key: &str) -> String {
    let mut items = String::new();
    for page in site.pages() {
        let label = if page.key == site.home() {
            let name = site_name.trim();
            if name.is_empty() {
                "Home".to_string()
            } else {
                name.to_string()
            }
        } else {
            page.stem().to_string()
        };
        items.push_str(&format!(
            "<li><a href=\"{}\">{}</a> <span class=\"orionml-toc-page__path\">{}</span></li>\n",
            page::escape(&href(toc_key, &page.key, site.home())),
            page::escape(&label),
            page::escape(&page.key),
        ));
    }
    format!("<ul class=\"orionml-toc-page\">\n{items}</ul>")
}
