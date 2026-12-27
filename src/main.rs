// oriondocs — a static site generator built on OrionML
//
// Output defaults to a **fragment** (like `cmark`): where that HTML goes and what
// styles wrap it are the caller's concern. `render --full` outputs a complete
// document (embedding this package's default stylesheet).

// These modules belong only to this binary; the library knows nothing about them
// — so they live in the `oriondocs` package and are invisible to `orionml::`
// (`pub(crate)`).
//
// Grouped by responsibility:
// - `cli`: argument definitions;
// - `render`: page shell;
// - `project`: project, site build, and preview commands;
// - `server`: HTTP/SSE for preview;
// - `support`: color, input limits, logging, and URL encoding/decoding.
#![forbid(unsafe_code)]
mod cli;
mod project;
mod render;
mod server;
mod support;

use cli::options::{Cli, Command, NAME};
use support::telemetry::install;

use std::process::ExitCode;

use clap::Parser;
use tracing::{debug, error};

fn main() -> ExitCode {
    // clap handles `--help` / `--version` / usage errors itself (the latter exit
    // with code 2, distinct from 1 for "ran but failed" — cmark makes the same
    // distinction)
    let cli = match Cli::try_parse() {
        // Note that nothing is written to stdout here: stdout is where output goes
        Ok(cli) => cli,
        Err(err) => {
            let _ = err.print();
            return match err.kind() {
                clap::error::ErrorKind::DisplayHelp
                | clap::error::ErrorKind::DisplayVersion
                | clap::error::ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => {
                    ExitCode::SUCCESS
                }
                _ => ExitCode::from(2),
            };
        }
    };

    // Install the subscriber only after parsing: otherwise a pile of logs would
    // already be emitted before even knowing whether the arguments are valid
    install(cli.debug);
    debug!(command = ?cli.command, "command");

    // `-C, --dir`: move the process there first — from this point on **every
    // relative path** (the starting point for searching upward for
    // oriondocs.toml, `render` inputs and attachments, and the "current
    // directory" when `init` is given none) is resolved from it, so none of the
    // subcommands below needs a single line changed.
    //
    // **Switch only once, here**, after parsing and before dispatch: commands do
    // not touch the process working directory themselves — tests run
    // concurrently, and mutating it inside a function would leak across them
    // (see the documentation on `new_page::create` for this rule)
    if let Some(dir) = &cli.workdir
        && let Err(error) = std::env::set_current_dir(dir)
    {
        // 1 (ran but failed), not 2: the arguments are valid, but the directory
        // cannot be entered
        error!("{NAME}: -C cannot enter {}: {error}", dir.display());
        return ExitCode::FAILURE;
    }

    // Each subcommand decides what "success" looks like for itself and returns
    // a **human-readable** failure reason
    let outcome = match &cli.command {
        Command::Init(options) => project::init::run(options),
        Command::New(options) => project::new_page::run(options),
        Command::Repair(_) => project::repair::run(),
        Command::Build(options) => project::build::run(options),
        Command::Serve(options) => project::serve::run(options),
    };

    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            error!("{NAME}: {message}");
            ExitCode::FAILURE
        }
    }
}
