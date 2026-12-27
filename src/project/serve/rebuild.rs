use std::path::{Path, PathBuf};

use crate::cli::options::Build;
use crate::project::{Project, build};
use crate::server::http;
use tracing::{debug, warn};

/// Build once and notify the browser
///
/// **Output goes into `cache/turn-N`, and the serving pointer moves only after everything is
/// written** — so cleanup and writes always happen where nobody is reading. After the pointer
/// moves, the old build stays around (a connection may still be reading it) and is cleaned up on
/// the build after next.
pub(super) fn rebuild(
    project: &Project,
    options: &Build,
    cache: &Path,
    root: &http::Root,
    generation: &http::Generation,
    turn: usize,
) {
    let into = cache.join(turn_dir(turn));
    // Injecting the refresh script happens **after this build succeeds**: a failed build isn't
    // even an output artifact, let alone something to inject into (the next `clean` would wipe it
    // too, wasting the work)
    let result = match build::build_into(project, options, &into) {
        Ok(built) => {
            inject(&into);
            Ok(built)
        }
        Err(message) => Err(message),
    };
    match result {
        Ok(built) => {
            build::report(&built);
            // **Move the pointer after everything is written**: before this line, requests still
            // read a complete previous build
            root.point_at(&into);
            http::bump(generation);
            debug!(pages = built.pages, turn, "rebuilt");
            // The build before that (two turns ago) is no longer needed — it may still be open
            // somewhere, but that is an already-closed response, so deleting it does no harm
            if turn >= 2 {
                let _ = std::fs::remove_dir_all(cache.join(turn_dir(turn - 2)));
            }
        }
        Err(message) => {
            // On failure, **stay on the old page**: the browser is still connected and will refresh
            // itself once the next build succeeds. This half-written output **does not move the
            // pointer** (that is how "stay on the old page" is implemented); the next build goes
            // into a different directory, leaving this one unattended
            warn!(turn, "this build failed: {message}");
        }
    }
}

/// Which subdirectory build `turn` goes into. ASCII only: the path name is not displayed, and
/// `std::env::temp_dir()` does not reliably interpret non-ASCII names under non-UTF-8 locales.
pub(super) fn turn_dir(turn: usize) -> String {
    format!("turn-{turn}")
}

/// Inject the long-lived connection script into every page
///
/// If `</body>` is missing, append at the end — that means the template was swapped out, and
/// **still working** is what matters
fn inject(site_dir: &Path) {
    let tag = format!(
        "<script data-orionml-version=\"{}\" data-orionml-mode=\"inline\" data-orionml-runtime=\"live-reload\">{}</script>\n",
        orionml::VERSION,
        http::LIVE_RELOAD
    );
    for file in pages_of(site_dir) {
        let Ok(html) = std::fs::read_to_string(&file) else {
            continue;
        };
        if html.contains(http::EVENTS_PATH) {
            continue;
        }
        let out = match html.rfind("</body>") {
            Some(at) => {
                let mut out = String::with_capacity(html.len() + tag.len());
                out.push_str(&html[..at]);
                out.push_str(&tag);
                out.push_str(&html[at..]);
                out
            }
            None => format!("{html}\n{tag}"),
        };
        if let Err(error) = std::fs::write(&file, out) {
            debug!(%error, page = %file.display(), "could not inject the script");
        }
    }
}

/// The pages in the output (`<key>/index.html` plus the one at the root)
pub(super) fn pages_of(site_dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(site_dir) else {
        return out;
    };
    let mut queue: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    queue.sort();
    while let Some(path) = queue.pop() {
        if path.is_file() {
            if path.extension().is_some_and(|one| one == "html") {
                out.push(path);
            }
            continue;
        }
        // `assets/` contains no pages, so no need to descend into it
        if path
            .file_name()
            .is_some_and(|one| one == crate::render::page::ASSET_DIR)
        {
            continue;
        }
        if let Ok(children) = std::fs::read_dir(&path) {
            queue.extend(children.filter_map(Result::ok).map(|entry| entry.path()));
        }
    }
    out
}
