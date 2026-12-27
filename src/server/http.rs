//! Local preview server.
//!
//! HTTP parsing and static files (MIME, range, HEAD, directory indexes, `..`
//! protection, chunked encoding) are delegated to [`axum`] + [`tower_http`]; this
//! module only keeps the three things this crate owns:
//!
//! 1. **The output root can be swapped**: [`Root`] holds a pointer. When the
//!    preview rebuilds, output goes to a new directory and the pointer is only
//!    moved after everything has been written. Requests see either a complete
//!    old build or a complete new build.
//! 2. **Live reload**: one long-lived SSE connection. When a rebuild finishes,
//!    [`Generation`] is incremented and the page script calls
//!    `location.reload()` upon receiving `message`.
//! 3. **File watching**: [`collect`] gives the polling loop in `serve` a
//!    "file → size/modification time" snapshot.
//!
//! The hand-written version had issues with request-line length, chunked
//! encoding, timeouts, and paths, so this HTTP layer is no longer implemented
//! from scratch.

use std::collections::BTreeMap;
use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{HeaderValue, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use futures_util::Stream;
use tower::ServiceExt;
use tower_http::services::ServeDir;
use tracing::debug;

/// The build currently being served
///
/// What changes is the **pointer**, not the directory contents: a rebuild writes
/// into a different directory and only moves the pointer after everything is
/// written. Each request therefore sees either a complete old build or a
/// complete new build, with **no window of being in the middle of
/// `remove_dir_all` or a half-written rebuild**.
#[derive(Debug, Clone)]
pub struct Root {
    dir: Arc<RwLock<PathBuf>>,
}

impl Root {
    /// Points at a directory that has no build yet — requests then get "no such
    /// page", not an empty file
    pub fn new(dir: PathBuf) -> Self {
        Root {
            dir: Arc::new(RwLock::new(dir)),
        }
    }

    /// Which directory this request is served from. **Read once per request**,
    /// not fixed when the root is created
    pub fn serving(&self) -> PathBuf {
        match self.dir.read() {
            Ok(dir) => dir.clone(),
            // Lock poisoning only happens when the previous holder panicked — the
            // value inside is still valid then, and the preview should keep
            // working (the crash was already reported)
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// Switch to a new build. **Only call this after all content is written**
    pub fn point_at(&self, dir: &Path) {
        match self.dir.write() {
            Ok(mut current) => *current = dir.to_path_buf(),
            Err(poisoned) => *poisoned.into_inner() = dir.to_path_buf(),
        }
    }
}

/// The long-lived connection. The page script connects to it, and the server
/// uses it to signal that a rebuild is ready
pub const EVENTS_PATH: &str = "/__oriondocs/events";

/// The small snippet injected into every page. **Only present on pages served
/// by `serve`**
///
/// It listens for `message`, not `reload` — the server sends `data: reload`,
/// which in SSE is "a `message` event whose payload is `reload`", **not** an
/// event named `reload`. The version with the wrong name **fires in no
/// browser**, and `EventSource` reports **no error** for listening to an event
/// the server never sends.
pub const LIVE_RELOAD: &str = concat!(
    "new EventSource(\"",
    "/__oriondocs/events",
    "\")",
    ".addEventListener(\"message\", () => location.reload());",
);

/// Rebuild counter. The browser watches whether it changes
pub type Generation = Arc<AtomicU64>;

/// A fresh counter
pub fn generation() -> Generation {
    Arc::new(AtomicU64::new(0))
}

/// Increment once — "the rebuild is ready, reload"
pub fn bump(generation: &Generation) {
    generation.fetch_add(1, Ordering::Relaxed);
}

/// The two things shared between routes
#[derive(Clone)]
struct AppState {
    root: Root,
    generation: Generation,
}

/// Accept connections until shut down. Callers usually run this on a dedicated
/// thread.
pub fn serve(listener: std::net::TcpListener, root: Root, generation: Generation) {
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            debug!(%error, "could not build the preview server runtime");
            return;
        }
    };

    runtime.block_on(async move {
        if let Err(error) = listener.set_nonblocking(true) {
            debug!(%error, "could not set the preview server to non-blocking");
            return;
        }
        let listener = match tokio::net::TcpListener::from_std(listener) {
            Ok(listener) => listener,
            Err(error) => {
                debug!(%error, "could not bind the preview server port");
                return;
            }
        };
        let app = router(root, generation);
        if let Err(error) = axum::serve(listener, app).await {
            debug!(%error, "preview server stopped");
        }
    });
}

/// Report "which address are we actually on" — port 0 is assigned by the
/// kernel, so we have to ask it
pub fn address_of(listener: &std::net::TcpListener) -> String {
    listener
        .local_addr()
        .map(|addr| addr.to_string())
        .unwrap_or_else(|_| "?".to_string())
}

fn router(root: Root, generation: Generation) -> Router {
    let state = AppState { root, generation };
    Router::new()
        .route(EVENTS_PATH, get(events))
        .fallback(static_files)
        .with_state(state)
}

/// SSE: poll the counter every 300ms and send a `data: reload` when it changes.
///
/// `Event::default().data("reload")` is a **`message`** event in the browser with
/// payload `reload` — matching the event name registered in [`LIVE_RELOAD`].
async fn events(
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let generation = state.generation;
    let stream = futures_util::stream::unfold(generation, |generation| async move {
        let seen = generation.load(Ordering::Relaxed);
        loop {
            tokio::time::sleep(Duration::from_millis(300)).await;
            if generation.load(Ordering::Relaxed) != seen {
                break;
            }
        }
        Some((Ok(Event::default().data("reload")), generation))
    });
    Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keep-alive"),
    )
}

/// Static files: `ServeDir` handles directory indexes, `/x` → `/x/` redirects,
/// range, HEAD, MIME, and `..` protection. The root is read once per request, so
/// there is no window between swapping the root and a request.
async fn static_files(State(state): State<AppState>, request: Request) -> Response {
    let root = state.root.serving();
    let service = ServeDir::new(root);
    let mut response = match service.oneshot(request).await {
        Ok(response) if response.status() == StatusCode::NOT_FOUND => return not_found(),
        // `ServeDir`'s response body is its own `ResponseBody`; convert it to
        // axum's `Body` so it can be returned directly from the handler
        Ok(response) => response.map(Body::new),
        Err(infallible) => match infallible {},
    };
    // Preview URLs stay the same across rebuilds, so caching would hide new content
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// HTML for a missing page. Easier to read than a bare `404 Not Found`, and
/// offers a direct link back to the site root.
fn not_found() -> Response {
    const BODY: &str = "<!DOCTYPE html>\n\
        <meta charset=\"utf-8\">\n\
        <title>Page not found</title>\n\
        <style>body{font:16px/1.7 system-ui,sans-serif;margin:4rem auto;max-width:32rem;padding:0 1rem}\n\
        a{color:#2f6fd0}</style>\n\
        <h1>Page not found</h1>\n\
        <p>The address is wrong, or this page has not been built yet. <a href=\"/\">Back to the site home</a></p>\n";
    let mut response = (
        StatusCode::NOT_FOUND,
        [(CONTENT_TYPE, "text/html; charset=utf-8")],
        BODY,
    )
        .into_response();
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

// ---------------------------------------------------------------- file watching

/// A small snapshot of a file: size and modification time. **Only these two are
/// compared** — contents are separate, and these are enough for "did it change?"
fn stamp(path: &Path) -> Option<(u64, std::time::SystemTime)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()?))
}

/// Recursively collect every file under those paths (a path that is itself a
/// file contributes just that file)
pub fn collect(paths: &[PathBuf]) -> BTreeMap<PathBuf, (u64, std::time::SystemTime)> {
    let mut out = BTreeMap::new();
    for path in paths {
        if path.is_file() {
            if let Some(mark) = stamp(path) {
                out.insert(path.clone(), mark);
            }
            continue;
        }
        walk(path, &mut out, 0);
    }
    out
}

/// Maximum directory-tree depth — content directories never go deeper than this
const MAX_DEPTH: usize = 32;

fn walk(dir: &Path, out: &mut BTreeMap<PathBuf, (u64, std::time::SystemTime)>, depth: usize) {
    if depth > MAX_DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        // Do not follow symlinks: loops like `pages/a -> .` would make this scan
        // grow exponentially and would pull filenames from outside the project
        // into the snapshot. `file_type()` reports the entry's own type without
        // following the link.
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            walk(&path, out, depth + 1);
        } else if let Some(mark) = stamp(&path) {
            out.insert(path, mark);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The snapshot does not follow symlinks: neither loops nor links pointing
    /// outside the project should be scanned
    #[cfg(unix)]
    #[test]
    fn the_watch_snapshot_does_not_follow_symlinks() {
        let dir = tempfile::tempdir().expect("can create temp dir");
        let outside = tempfile::tempdir().expect("can create temp dir");
        std::fs::write(dir.path().join("real-file.orionml"), "body").expect("can write");
        std::fs::write(outside.path().join("outside.orionml"), "outside").expect("can write");
        std::os::unix::fs::symlink(dir.path(), dir.path().join("loop")).expect("can create");
        std::os::unix::fs::symlink(
            outside.path().join("outside.orionml"),
            dir.path().join("outside-link.orionml"),
        )
        .expect("can create");

        let seen = collect(&[dir.path().to_path_buf()]);
        assert!(seen.contains_key(&dir.path().join("real-file.orionml")));
        assert!(!seen.contains_key(&dir.path().join("loop/real-file.orionml")));
        assert!(!seen.contains_key(&dir.path().join("outside-link.orionml")));
    }

    /// Swapping the root swaps the pointer: readers of the old directory are
    /// unaffected, and new requests read from the new directory
    #[test]
    fn the_root_pointer_swaps_instead_of_wiping() {
        let first = tempfile::tempdir().expect("can create temp dir");
        let second = tempfile::tempdir().expect("can create temp dir");
        std::fs::write(first.path().join("index.html"), "one").expect("can write");
        std::fs::write(second.path().join("index.html"), "two").expect("can write");

        let root = Root::new(first.path().to_path_buf());
        assert_eq!(root.serving(), first.path());
        root.point_at(second.path());
        assert_eq!(root.serving(), second.path());
    }

    /// The event name registered in the page matches the one the server sends
    #[test]
    fn the_script_listens_for_message() {
        assert!(
            LIVE_RELOAD.starts_with(r#"new EventSource("#),
            "script must start with new EventSource(: {LIVE_RELOAD}"
        );
        assert!(
            !LIVE_RELOAD.contains("new.orionml"),
            "unexpected text mixed into the script: {LIVE_RELOAD}"
        );
        assert!(
            LIVE_RELOAD.contains(&format!("\"{EVENTS_PATH}\"")),
            "{LIVE_RELOAD}"
        );
        assert!(LIVE_RELOAD.contains("location.reload()"));
        assert!(LIVE_RELOAD.contains(r#"addEventListener("message""#));
        assert!(!LIVE_RELOAD.contains("</script"));
    }

    fn app(root: Root) -> Router {
        router(root, generation())
    }

    #[tokio::test]
    async fn static_files_are_served_with_their_mime() {
        let dir = tempfile::tempdir().expect("can create temp dir");
        std::fs::write(dir.path().join("index.html"), "<h1>Home</h1>").expect("can write");
        std::fs::write(dir.path().join("site.css"), ".a{}").expect("can write");

        let response = app(Root::new(dir.path().to_path_buf()))
            .oneshot(
                Request::builder()
                    .uri("/")
                    .body(Body::empty())
                    .expect("can create request"),
            )
            .await
            .expect("can get response");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|value| value.to_str().ok()),
            Some("text/html")
        );

        let css = app(Root::new(dir.path().to_path_buf()))
            .oneshot(
                Request::builder()
                    .uri("/site.css")
                    .body(Body::empty())
                    .expect("can create request"),
            )
            .await
            .expect("can get response");
        assert_eq!(css.status(), StatusCode::OK);
        assert!(
            css.headers()
                .get(CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| value.starts_with("text/css")),
            "{:?}",
            css.headers().get(CONTENT_TYPE)
        );
    }

    /// Directory URLs get a trailing slash: `/guide` redirects to `/guide/` so
    /// relative links resolve at the right level
    #[tokio::test]
    async fn a_directory_without_a_slash_is_redirected() {
        let dir = tempfile::tempdir().expect("can create temp dir");
        std::fs::create_dir_all(dir.path().join("guide")).expect("can create");
        std::fs::write(dir.path().join("guide/index.html"), "content").expect("can write");

        let response = app(Root::new(dir.path().to_path_buf()))
            .oneshot(
                Request::builder()
                    .uri("/guide")
                    .body(Body::empty())
                    .expect("can create request"),
            )
            .await
            .expect("can get response");
        assert!(
            response.status().is_redirection(),
            "should redirect: {}",
            response.status()
        );
    }

    /// A missing page gets our HTML 404, not an empty response
    #[tokio::test]
    async fn a_missing_page_gets_the_html_404() {
        let dir = tempfile::tempdir().expect("can create temp dir");
        let response = app(Root::new(dir.path().to_path_buf()))
            .oneshot(
                Request::builder()
                    .uri("/no-such-page")
                    .body(Body::empty())
                    .expect("can create request"),
            )
            .await
            .expect("can get response");
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert!(
            response
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| value.starts_with("text/html")),
            "{:?}",
            response.headers().get(CONTENT_TYPE)
        );
    }

    /// `..` cannot escape the output root — that is the library's path
    /// validation, not ours
    #[tokio::test]
    async fn parent_segments_do_not_escape_the_root() {
        let dir = tempfile::tempdir().expect("can create temp dir");
        std::fs::write(dir.path().join("index.html"), "Home").expect("can write");
        let response = app(Root::new(dir.path().to_path_buf()))
            .oneshot(
                Request::builder()
                    .uri("/../Cargo.toml")
                    .body(Body::empty())
                    .expect("can create request"),
            )
            .await
            .expect("can get response");
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    /// The event stream itself: response headers must be SSE, and it must not
    /// block the handler from returning
    #[tokio::test]
    async fn the_event_stream_answers_with_sse_headers() {
        let dir = tempfile::tempdir().expect("can create temp dir");
        let response = app(Root::new(dir.path().to_path_buf()))
            .oneshot(
                Request::builder()
                    .uri(EVENTS_PATH)
                    .body(Body::empty())
                    .expect("can create request"),
            )
            .await
            .expect("can get response");
        assert_eq!(response.status(), StatusCode::OK);
        assert!(
            response
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| value.starts_with("text/event-stream")),
            "{:?}",
            response.headers().get(CONTENT_TYPE)
        );
    }
}
