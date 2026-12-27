//! `oriondocs build` — render `pages/` into a statically deployable site.
//!
//! ## What happens in one pass
//!
//! 1. Find the project (walk up from the current directory looking for `oriondocs.toml`);
//! 2. Scan `pages/`, collecting `.orionml` and `.md` files (see [`Site`]);
//! 3. Render each page once, wrap it in the full-page shell, and write `site_dir/<key>/index.html`;
//! 4. Say clearly in the report **what happened**: where broken links are, which blocks are
//!    unknown, and which files in `pages/` didn't make it into the site.
//!
//! ## Why output is directories instead of files
//!
//! `pages/guide/intro.orionml` → `build/guide/intro/index.html`. This keeps internal links
//! **relative**, like `../manual/`; if the whole site is copied elsewhere, mounted under a
//! subpath, or opened directly in a browser via `build/index.html`, the links still work —
//! whereas absolute paths like `/manual/` only work when the site sits at the domain root.
//!
//! ## Broken links
//!
//! The internal-link resolver only recognizes pages in `pages/`; if it can't resolve one,
//! it's a broken link (rendered as `wikilink--missing`, without an `href`). By default it
//! is **only reported**, not treated as a build failure — linking to pages not yet written
//! is normal. Only `--strict` turns it into a non-zero exit code.

const NOJEKYLL: &str = ".nojekyll";

mod clean;
mod files;
mod nav;
mod page;
mod report;
mod toc;

pub use report::{Built, report};

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::cli::options::Build;
use crate::project::assets;
use crate::project::site::{Missing, Page, Site};
use crate::project::{self, Project, ensure_dir, shown};
use crate::render::context::template_pages;
use crate::render::page as shell;
use crate::render::page::ExternalScript;

use orionml::{BuildMode, EnvSnapshot, Parser};
use tracing::debug;

use clean::{check_clean, clean, real_path, staging_dir, swap_into_place};
use files::{copy_override, favicon, logo};
use nav::{nav_for, resolve_nav};
use page::{PageBody, chrome, effective_jobs, generated_body, render_page};
use report::Broken;

pub fn run(options: &Build) -> Result<(), String> {
    let project = Project::open()?;
    // Use the real path for the swap: if `build/` is a symlink pointing elsewhere, the
    // temporary directory must be on the same filesystem for `rename` to be atomic.
    let site_dir = real_path(&project.site_dir());

    // Verify the final directory first: it must be safe to use as the site root.
    // **Verify, don't delete** — this version builds into a temporary directory alongside
    // it and only swaps names once everything succeeds; on failure the old site stays
    // completely untouched.
    check_clean(&project, &site_dir, options.allow_outside)?;
    let staging = staging_dir(&site_dir)?;
    debug!(
        root = %project.root.display(),
        site = %site_dir.display(),
        staging = %staging.display(),
        jobs = options.jobs,
        "preparing build"
    );
    let mut built = match build_into(&project, options, &staging) {
        Ok(built) => built,
        Err(error) => {
            // A failed pass doesn't swap names and leaves no temporary directory — the
            // next build starts from a clean place
            let _ = std::fs::remove_dir_all(&staging);
            return Err(error);
        }
    };
    built.site_dir = site_dir.clone();
    report(&built);

    // `--strict`: turn "has problems" into a non-zero exit code, ready for CI.
    // This must run before the swap — a failed pass shouldn't replace the old site.
    if options.strict && built.has_problems() {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(format!(
            "unresolved problems (--strict): {} broken links, {} pages with block problems, {} missing resources; \
             old site not replaced",
            built.links.len(),
            built.broken.len(),
            built.absent.len()
        ));
    }

    // Only swap names after everything is written. Backup → rename new directory → delete
    // backup; if any intermediate step fails, restore as much as possible.
    swap_into_place(&staging, &site_dir)?;
    Ok(())
}

/// Build the site once into the **given directory**.
///
/// The directory is a parameter rather than the project's own `site_dir`: `serve` builds
/// into a temporary directory and leaves the user's `build/` alone (something half-built
/// during preview shouldn't be treated as output).
///
/// Keeping it separate from [`run`] also makes it directly testable: the project root is
/// given, so there's no need to touch the process's current directory (tests run
/// concurrently, and touching it risks cross-talk).
pub fn build_into(project: &Project, options: &Build, site_dir: &Path) -> Result<Built, String> {
    let pages_dir = project.pages_dir();
    if !pages_dir.is_dir() {
        return Err(format!(
            "content directory does not exist ({})\neither the project isn't set up yet, or pages_dir in oriondocs.toml points to the wrong place",
            shown(&pages_dir)
        ));
    }

    let site = Site::collect(&pages_dir, &project.config.index)?;
    let templates = templates_of(project)?;
    let site_files = shell::SiteFiles::load(project, options.builtin)?;
    // Builtin mode only uses the built-in site template, CSS, JS, and page shell; extra
    // styles/scripts from the config and overrides are skipped, otherwise they could
    // bypass `--builtin`.
    let extra_css = if options.builtin {
        Vec::new()
    } else {
        read_all(project, &project.config.extra_css, "extra_css")?
    };
    let extra_js = if options.builtin {
        Vec::new()
    } else {
        read_all(project, &project.config.extra_js, "extra_js")?
    };

    // Wipe the target directory first: a temporary directory may contain leftovers from
    // a previous crash, and `serve` and tests build directly into the given directory —
    // without cleaning, they'd mix with this pass's output.
    clean(project, site_dir, options.allow_outside)?;
    ensure_dir(site_dir)?;

    let env = EnvSnapshot::capture().with_build_mode(BuildMode::Full);
    let env_json = env.to_js_json();
    let mut parser = Parser::new().with_env(env);
    parser.max_depth = project.config.max_template_depth;
    if let Some(templates) = &templates {
        parser.layer_templates(templates.clone());
    }
    let mut site = Arc::new(site);
    let missing: Arc<Mutex<Vec<Missing>>> = Arc::new(Mutex::new(Vec::new()));

    // How to load mermaid / math frontend scripts
    let external_script = match options.external_script.as_str() {
        "none" => ExternalScript::None,
        _ => ExternalScript::Cdn,
    };

    // Table-of-contents page: the page named by `toc` in the config (default `contents`
    // in the skeleton), generated and inserted into the site — nav resolution and
    // internal links can point to it, and it counts toward the page count in the report
    let toc_key = project
        .config
        .toc
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_string();
    if !toc_key.is_empty() {
        Arc::make_mut(&mut site).insert(Page {
            source: PathBuf::new(),
            key: toc_key.clone(),
            output: PathBuf::new(),
        })?;
    }

    // Navigation: the configured entries + the automatically added contents button,
    // with relative addresses resolved against the site
    let nav = resolve_nav(&project.config.nav, &toc_key, &site)?;

    // Copy assets from the site's own `assets/` (falling back to the built-in copy) into
    // the output: pages reference `assets/orionml.css`, so those bytes must actually be
    // there. Inlining it into every page would mean dozens of copies for dozens of pages.
    let assets = shell::copy_assets_with(&site_files, site_dir)?;
    debug!(assets, "assets copied into output");

    // The favicon for the browser tab: also a page asset, likewise stored under `assets/`.
    // Page addresses get prefixed according to each page's depth, so what's stored here is
    // the copy **relative to the site root**
    let favicon = favicon(project, site_dir)?;

    // The icon next to the site name in the header: same path as favicon (same config
    // shape, same destination)
    let logo = logo(project, site_dir)?;

    // An empty file whose job is to make GitHub Pages **not run Jekyll**.
    //
    // Jekyll treats directories starting with `_` or named `.git` as internal data
    // structures and **silently drops** them — so `pages/_drafts/some-page.orionml`
    // produces `build/_drafts/some-page/index.html` but 404s after pushing, with no error.
    // Other static hosts ignore this file; one extra byte is harmless.
    project::write_file(&site_dir.join(NOJEKYLL), "")?;

    // First collect each page's body (can be parallel), then write to disk serially.
    //
    // Parallelism only covers "read → parse → scan addresses": that's the bulk of CPU
    // work and touches read-only data only; writing files, copying assets, and
    // bookkeeping stay serial below to avoid two pages writing the same `assets/` file.
    let pages = site.pages();
    let jobs = effective_jobs(options.jobs, pages.len());
    let mut bodies: Vec<Option<Result<PageBody, String>>> =
        (0..pages.len()).map(|_| None).collect();

    if jobs <= 1 {
        for (index, page) in pages.iter().enumerate() {
            let body = if page.source.as_os_str().is_empty() {
                Ok(generated_body(project, &site, page))
            } else {
                render_page(
                    project,
                    &site,
                    &pages_dir,
                    site_dir,
                    &parser,
                    &missing,
                    page,
                    &site.assets_href(&page.key),
                )
            };
            bodies[index] = Some(body);
        }
    } else {
        let next = std::sync::atomic::AtomicUsize::new(0);
        let slots = Mutex::new(&mut bodies);
        std::thread::scope(|scope| {
            for _ in 0..jobs {
                scope.spawn(|| {
                    loop {
                        let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(page) = pages.get(index) else {
                            break;
                        };
                        let body = if page.source.as_os_str().is_empty() {
                            Ok(generated_body(project, &site, page))
                        } else {
                            render_page(
                                project,
                                &site,
                                &pages_dir,
                                site_dir,
                                &parser,
                                &missing,
                                page,
                                &site.assets_href(&page.key),
                            )
                        };
                        slots
                            .lock()
                            .expect("worker thread lock should not be poisoned")[index] =
                            Some(body);
                    }
                });
            }
        });
    }

    let mut absent: Vec<String> = Vec::new();
    let mut copied: Vec<PathBuf> = Vec::new();
    let mut taken: Vec<String> = Vec::new();
    let mut broken = Broken::default();

    for (index, page) in pages.iter().enumerate() {
        let body = bodies[index]
            .take()
            .expect("every page should have a result")?;

        // Write assets to disk: `assets/orionml-<hash>.css|js`, skipping if already
        // present (shared across pages)
        let assets_dir = site_dir.join(shell::ASSET_DIR);
        if !body.assets.is_empty() {
            std::fs::create_dir_all(&assets_dir)
                .map_err(|error| format!("cannot create {}: {error}", assets_dir.display()))?;
            for asset in &body.assets {
                let path = assets_dir.join(asset.file_name());
                if !path.exists() {
                    std::fs::write(&path, &asset.content)
                        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
                }
            }
        }

        assets::copy(&body.wanted, &mut copied)
            .map_err(|error| format!("cannot copy assets: {error}"))?;
        for one in &body.wanted {
            let relative = one
                .from
                .strip_prefix(&pages_dir)
                .expect("assets are all inside the content directory")
                .to_string_lossy()
                .replace('\\', "/");
            if !taken.contains(&relative) {
                taken.push(relative);
            }
        }
        absent.extend(body.absent);
        broken.add(page, body.problems);

        let assets_prefix = site.assets_href(&page.key);
        let title = body.title;
        let mut body_html = body.html;
        for script in &body.scripts {
            body_html.push_str(script);
        }
        // `::css` collected from the body comes before the author-configured
        // `--css/extra_css`, which still overrides last
        let mut page_css = Vec::with_capacity(body.styles.len() + extra_css.len());
        page_css.extend(body.styles);
        page_css.extend(extra_css.iter().cloned());
        let nav = nav_for(&nav, &page.key, site.home());
        // The header icon uses the same address scheme: prefixed by this page's depth
        // (`../../assets/…`)
        let logo = logo
            .as_deref()
            .map(|name| format!("{assets_prefix}/{name}"))
            .unwrap_or_default();
        let document = shell::document_with_template(
            &shell::Page {
                title: &title,
                lang: project.config.lang.as_deref(),
                theme: Some(project.config.theme.as_str()),
                chrome: chrome(project, &parser, &nav, &logo, &site, &missing, page)?,
                canonical: shell::Canonical {
                    root: project.config.base_url.clone(),
                    path: page.url_path(site.home()),
                },
                // For nested pages the icon address must count the depth correctly too
                // (`../../assets/logo.svg`) — `favicon` stores the copy relative to the
                // site root
                favicon: favicon
                    .as_deref()
                    .map(|name| format!("{assets_prefix}/{name}"))
                    .as_deref(),
                body: &body_html,
                toc: &body.sidebar,
                extra_css: &page_css,
                extra_js: &extra_js,
                assets: shell::Assets::Linked(assets_prefix.clone()),
                external_script,
                features: body.features,
                env_json: &env_json,
            },
            &site_files.template,
        );
        project::write_file(&site_dir.join(&page.output), &document)?;
        debug!(page = %page.key, out = %page.output.display(), "page");
    }

    // Override layer: copy `override/` into the output as-is, overwriting duplicates.
    // Builtin mode leaves it alone — it could clobber built-in files after assets are
    // copied.
    if !options.builtin {
        copy_override(project, site_dir)?;
    }

    let mut links: Vec<String> = missing
        .lock()
        .map(|list| {
            list.iter()
                .map(|one| format!("{} → [[{}]] ({})", one.page, one.target, one.why))
                .collect()
        })
        .unwrap_or_default();
    // Under parallel rendering the order `missing` is recorded depends on thread
    // scheduling; sort by string so the report is reproducible
    links.sort();
    debug!(
        pages = site.pages().len(),
        links = links.len(),
        resources = copied.len(),
        "site built"
    );

    // Non-page files under `pages/` have two fates: if referenced they go into
    // `assets/`, otherwise they sit unused
    let idle: Vec<String> = site
        .others()
        .iter()
        .filter(|relative| !taken.iter().any(|one| one == *relative))
        .cloned()
        .collect();

    Ok(Built {
        site_dir: site_dir.to_path_buf(),
        pages: site.pages().len(),
        resources: copied.len(),
        links,
        broken: broken.pages.clone(),
        broken_unknown: broken.unknown,
        broken_misused: broken.misused,
        absent,
        duplicates: site.duplicates().to_vec(),
        idle,
    })
}

/// The favicon for the browser tab: copied into `assets/`, returning the location
/// relative to the site root (pages add a prefix based on their depth).
///
/// If configured but unreadable, **return an error** — that's a typo, and an unreadable
/// little icon would just quietly make the browser draw a default one.
fn templates_of(project: &Project) -> Result<Option<orionml::TemplatePages>, String> {
    let dir = project.templates_dir();
    if dir.is_dir() {
        Ok(Some(template_pages(&dir)?))
    } else {
        debug!(dir = %dir.display(), "no template pages directory; using the library's built-in standard library");
        Ok(None)
    }
}

/// Read the extra CSS / JS referenced in the config
fn read_all(project: &Project, paths: &[PathBuf], what: &str) -> Result<Vec<String>, String> {
    paths
        .iter()
        .enumerate()
        .map(|(index, path)| {
            let full = project.contained(path, &format!("{what}[{index}]"))?;
            crate::support::limits::read_text(&full)
        })
        .collect()
}

#[cfg(test)]
mod tests;
