//! Logging: installs the `tracing` subscriber.
//!
//! By default it installs an **INFO**-level `fmt` subscriber writing to
//! **stderr** — so `oriondocs guide.oriondocs > output.html` produces a file with no
//! log lines, while reports like "which pages were built" and "how many broken
//! links" remain visible. `--debug` lowers the level to DEBUG, exposing
//! diagnostics such as render size and scan results.

use std::sync::Once;

static INSTALLED: Once = Once::new();

/// Install the subscriber. `debug` sets the minimum level; repeated calls are
/// harmless (`Once`).
pub fn install(debug: bool) {
    // Do not read RUST_LOG: EnvFilter would pull in matchers and regex (two
    // extra transitive crates), and this command-line tool has a zero-dependency
    // policy. To adjust levels, change the line below.
    use tracing_subscriber::filter::{LevelFilter, Targets};
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;

    let level = if debug {
        LevelFilter::DEBUG
    } else {
        LevelFilter::INFO
    };
    let ansi = {
        use std::io::IsTerminal;
        std::io::stderr().is_terminal()
    };
    INSTALLED.call_once(|| {
        // Relax the level to DEBUG only for our two crates: dependencies like
        // html5ever log tree construction token by token at DEBUG, which would
        // drown out the lines we actually want once `--debug` is on.
        let filter = Targets::new()
            .with_default(LevelFilter::INFO)
            .with_target("orionml", level)
            .with_target("orionml_cli", level);
        tracing_subscriber::registry()
            .with(
                tracing_subscriber::fmt::layer()
                    .with_writer(std::io::stderr)
                    .with_ansi(ansi)
                    .with_target(false)
                    .without_time(),
            )
            .with(filter)
            .init();
    });
}
