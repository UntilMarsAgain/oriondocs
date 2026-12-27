//! `oriondocs serve` — local preview; change one character and the browser refreshes itself.
//!
//! Three things:
//!
//! 1. **Build once** into a temporary directory (not your `build/` — work-in-progress preview output
//!    should not be treated as a build artifact), and inject a long-lived connection script
//!    ([`crate::server::http::LIVE_RELOAD`]) into every page;
//! 2. **Watch** `pages/`, `templates/`, `oriondocs.toml`, plus the files named in config
//!    (`extra_css` / `extra_js` / `favicon` — they are read on every site build);
//! 3. **Rebuild on every change**; when the rebuild succeeds, bump the counter, and the browser
//!    refreshes itself.
//!
//! ## Why watching uses polling instead of inotify
//!
//! inotify would add another dependency tree (`notify` → inotify/mio/crossbeam…), while a docs
//! site's file tree is small enough to scan every half second. Dropping a dependency tree buys
//! **portability everywhere** (macOS, Windows, bind mounts in containers, cloud-sync folders —
//! inotify often misbehaves in those places).
//!
//! The cost is up to half a second between a change and a refresh. For "change a character and
//! take a look", that is imperceptible.

mod rebuild;
mod temp;
mod watch;

#[cfg(test)]
mod tests;

use std::io::ErrorKind;
use std::net::TcpListener;
use std::time::Duration;

use crate::cli::options::{Build, Serve};
use crate::project::{Project, shown};
use crate::server::http;
use tracing::{debug, info, warn};

use rebuild::{rebuild, turn_dir};
use temp::cache_dir;
use watch::{Watch, watched};

/// How often to check for changes
const POLL: Duration = Duration::from_millis(500);

/// Editors often save a file by truncating then writing, with only a few milliseconds between
/// the two writes. After spotting a change, scan a few more times and only rebuild once it has
/// stayed unchanged for this long — otherwise the page flashes a half-written result
const SETTLE: Duration = Duration::from_millis(120);

/// Maximum number of ports to probe upward when the requested port is in use.
const MAX_PORT_PROBES: u16 = 100;

/// Bind the listening port. If the port is in use, probe upward for a free port and return the
/// port actually used (`None` when the port is unchanged or 0 was requested).
fn bind_listener(host: &str, port: u16) -> Result<(TcpListener, Option<u16>), String> {
    if port == 0 {
        let listener = TcpListener::bind((host, 0))
            .map_err(|error| format!("cannot bind {host}:0: {error}"))?;
        return Ok((listener, None));
    }
    let last = port.saturating_add(MAX_PORT_PROBES);
    let mut last_error = None;
    for candidate in port..=last {
        match TcpListener::bind((host, candidate)) {
            Ok(listener) => {
                let actual = (candidate != port).then_some(candidate);
                return Ok((listener, actual));
            }
            Err(error) if error.kind() == ErrorKind::AddrInUse => {
                last_error = Some(error);
            }
            Err(error) => return Err(format!("cannot bind {host}:{candidate}: {error}")),
        }
    }
    Err(format!(
        "{host}:{port} cannot bind: ports {port}..={last} are all in use{}",
        last_error
            .map(|error| format!(" ({error})"))
            .unwrap_or_default()
    ))
}

pub fn run(options: &Serve) -> Result<(), String> {
    let project = Project::open()?;

    // Bind the port first: a busy port must be reported **before starting the server**, not after
    // it is already up
    let (listener, probed) = bind_listener(&options.host, options.port)?;
    let address = http::address_of(&listener);
    if let Some(port) = probed {
        warn!(
            "Port {} is already in use; using {address} (port {port}) instead",
            options.port
        );
    }
    if !matches!(options.host.as_str(), "127.0.0.1" | "localhost" | "::1") {
        warn!(
            "serve is a local preview server with no authentication or access control; \
             binding to {} lets others on the same network read the entire site",
            options.host
        );
    }

    // Cache directory: each build goes into **its own subdirectory** (`turn-N`), and the pointer
    // moves only once it is complete. So "wipe the output directory" always deletes the one nobody
    // is reading — refreshing mid-edit never hits a half-written page or vanished CSS
    let cache = cache_dir()?;
    let root = http::Root::new(cache.join(turn_dir(0)));
    let generation = http::generation();
    let for_server = std::sync::Arc::clone(&generation);
    let for_root = root.clone();
    std::thread::spawn(move || http::serve(listener, for_root, for_server));

    info!("Site at http://{address}/ (Ctrl-C to stop)");
    info!("Output to {}", shown(&cache));
    debug!(turn = 0, cache = %cache.display(), "preview started");

    // Watched: pages, templates, config, plus the files named in config
    let mut watch = Watch::new(watched(&project));
    let options = Build {
        clean: false,
        strict: false,
        builtin: options.builtin,
        external_script: String::from("cdn"),
        jobs: 0,
        // Preview builds go into the system temp directory, outside the project — this flag is
        // true only here
        allow_outside: true,
    };

    // Build once up front so the page can be opened right away
    let mut turn = 0usize;
    rebuild(&project, &options, &cache, &root, &generation, turn);

    loop {
        // Wait for a change; once one arrives, let it settle, then collect it
        watch.wait(POLL);
        if !watch.settle(SETTLE) {
            // Something keeps writing: don't stay stuck here; build once and keep watching next
            // round
            debug!(
                "did not settle after {} ms; building anyway",
                SETTLE.as_millis()
            );
        }
        let Some(changed) = watch.diff() else {
            continue;
        };
        info!(
            "changed {} — rebuilding",
            changed
                .iter()
                .map(|one| one.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        );
        turn += 1;
        rebuild(&project, &options, &cache, &root, &generation, turn);
    }
}
