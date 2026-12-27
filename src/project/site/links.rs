use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use orionml::render::{LinkResolver, ResolvedLink};
use tracing::debug;

use crate::support::url::encode_href;

use super::paths::{check_key, is_template_target, normalize};
use super::{Missing, Page, Site};

/// The in-site link resolver: **one per page** (relative URLs depend on where the current page is),
/// but all red links are recorded in a **single site-wide** table.
pub struct Links {
    site: Arc<Site>,
    /// Key of the current page (used to compute relative URLs)
    from: String,
    /// Attribution in the red-link report: page key for body content, fixed `footer` for footer
    report_page: String,
    /// Site-wide red-link list
    missing: Arc<Mutex<Vec<Missing>>>,
    /// Configured `[interwiki]` namespaces → URL templates
    interwiki: Arc<BTreeMap<String, String>>,
}

impl Links {
    /// Create a resolver for a page. Red links are recorded in `missing`
    pub fn for_page(site: Arc<Site>, page: &Page, missing: Arc<Mutex<Vec<Missing>>>) -> Links {
        debug!(page = %page.key, "link resolver for this page");
        Links {
            site,
            from: page.key.clone(),
            report_page: page.key.clone(),
            missing,
            interwiki: Arc::new(BTreeMap::new()),
        }
    }

    /// Attach the site's `[interwiki]` table to this resolver.
    pub fn with_interwiki(mut self, interwiki: Arc<BTreeMap<String, String>>) -> Links {
        self.interwiki = interwiki;
        self
    }

    /// The footer is rendered on every page, but each red link is reported only once,
    /// attributed to `footer`. `from` still uses the current page — relative URLs must be
    /// computed from this page's depth.
    pub fn for_footer(site: Arc<Site>, page: &Page, missing: Arc<Mutex<Vec<Missing>>>) -> Links {
        Links {
            site,
            from: page.key.clone(),
            report_page: "footer".to_string(),
            missing,
            interwiki: Arc::new(BTreeMap::new()),
        }
    }

    /// Record one red link. **If the lock can't be acquired, treat it as if nothing happened** —
    /// a missing report entry is better than a panic
    fn note(&self, target: &str, why: String) {
        if let Ok(mut list) = self.missing.lock() {
            let already = list
                .iter()
                .any(|one| one.page == self.report_page && one.target == target.trim());
            if !already {
                list.push(Missing {
                    page: self.report_page.clone(),
                    target: target.trim().to_string(),
                    why,
                });
            }
        }
    }
}

impl LinkResolver for Links {
    fn resolve(&self, target: &str) -> Option<ResolvedLink> {
        // A template page is not a site page — it is a file that defines a template and does not
        // enter the site. Treating it as a red link is correct, but it is not a "missing page", so
        // it does not go into the report
        if is_template_target(target) {
            debug!(target, "points to a template page, not a site page");
            return None;
        }

        // Cross-site links: `[[namespace:NAME]]` uses the `[interwiki]` table. The namespace
        // is matched case-insensitively, and the NAME is percent-encoded before substitution.
        let trimmed = target.trim();
        if let Some((prefix, name)) = trimmed.split_once(':') {
            let prefix = prefix.trim();
            if let Some((namespace, template)) = self
                .interwiki
                .iter()
                .find(|(namespace, _)| namespace.trim().eq_ignore_ascii_case(prefix))
            {
                let name = name.trim();
                if name.is_empty() {
                    self.note(target, "interwiki link is missing a page name".to_string());
                    return None;
                }
                let encoded = encode_href(name);
                let template = template.trim();
                let url = if template.contains("$1") {
                    template.replace("$1", &encoded)
                } else {
                    format!("{template}{encoded}")
                };
                return Some(
                    ResolvedLink::link(url)
                        .attribute("class", "orionml-wikilink--interwiki")
                        .attribute("data-orionml-interwiki", namespace.trim().to_string())
                        .attribute("rel", "noopener"),
                );
            }
        }

        let key = normalize(target)?;
        // A link pointing to `..` is not a site page; treat it as a red link and don't let it
        // become a path in the output.
        if check_key(&key).is_err() {
            return None;
        }

        if let Some(page) = self.site.by_key(&key) {
            return Some(self.link_to(page));
        }

        let candidates = self.site.by_stem(&key);
        match candidates.as_slice() {
            [page] => Some(self.link_to(page)),
            [] => {
                self.note(target, "no such page in the site".to_string());
                None
            }
            _ => {
                let keys: Vec<&str> = candidates.iter().map(|page| page.key.as_str()).collect();
                self.note(
                    target,
                    format!("several pages share this name: {}", keys.join(", ")),
                );
                None
            }
        }
    }
}

impl Links {
    /// Resolve to a link with an `href`. Also records **which page it lands on** as an attribute —
    /// with a bare filename like `[[getting-started]]`, the body text alone doesn't reveal which directory that
    /// page is in
    fn link_to(&self, page: &Page) -> ResolvedLink {
        ResolvedLink::link(self.site.href(&self.from, &page.key))
            .attribute("data-orionml-page", page.key.clone())
    }
}
