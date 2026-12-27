//! Command-line arguments: **subcommands** and their respective options.
//!
//! Commands revolve around a **project** ([`Init`] / [`New`] / [`Build`] / [`Serve`] / [`Repair`]):
//! a directory containing `oriondocs.toml`, `pages/`, `templates/`, and `build/` that can produce a whole site of static pages.
//!
//! `--debug` / `--help` / `--version` / `-C, --dir` are **global** (`global = true`) —
//! they are unrelated to "what to do" (`-C` specifies **where to do it**); defining them on
//! subcommands would make it seem like `oriondocs -d build` does not work.

mod build;
mod help;
mod project;
mod serve;

pub use build::Build;
pub use project::{Init, New, Repair};
pub use serve::Serve;

use std::path::PathBuf;

use clap::{Parser, Subcommand};

use help::{HELP_NOTE, HELP_TEMPLATE_BARE, TOP_HELP_TEMPLATE};

pub const NAME: &str = "oriondocs";

/// Build an OrionML project into a static site
#[derive(Parser, Debug)]
#[command(
    name = "oriondocs",
    version,
    about,
    long_about = None,
    after_help = HELP_NOTE,
    help_template = TOP_HELP_TEMPLATE,
    override_usage = "oriondocs <COMMAND> [OPTIONS]",
    disable_help_flag = true,
    disable_version_flag = true,
    // Global `-V` is passed down to every subcommand, so each subcommand itself needs a version to report;
    // otherwise both `oriondocs build -V` and `Cli::command().debug_assert()` would blow up
    propagate_version = true,
    // The description in `oriondocs help build` is fixed English text from clap, and `-h` works on every subcommand
    disable_help_subcommand = true,
    subcommand_required = true,
    arg_required_else_help = true,
)]
pub struct Cli {
    /// What to do
    #[command(subcommand)]
    pub command: Command,

    /// Enable DEBUG-level logging (stderr)
    #[arg(short, long, global = true)]
    pub debug: bool,

    // The field name is `workdir`, not `dir` — `init`'s **positional argument** occupies the `dir` id,
    // and colliding ids make `Cli::command().debug_assert()` blow up immediately (see the_command_definition_is_valid).
    // Use `//` instead of `///`: docs go into `--help`, and this note is for people editing the code, not users
    /// Change to this directory before doing anything (the `-C` from `make -C` / `git -C`)
    ///
    /// From that point on, all relative paths are resolved from it: the starting point for searching upward
    /// for `oriondocs.toml`, and the "current directory" used by `init` when no directory is given.
    #[arg(short = 'C', long = "dir", global = true, value_name = "DIR")]
    pub workdir: Option<PathBuf>,

    /// Show help
    #[arg(short = 'h', long, action = clap::ArgAction::Help, global = true)]
    pub help: Option<bool>,

    /// Show version
    #[arg(short = 'V', long, action = clap::ArgAction::Version, global = true)]
    pub version: Option<bool>,
}

/// Subcommands. The name is the word on the command line (`oriondocs build`), so this layer does not add `#[command(name)]`.
#[derive(Subcommand, Debug)]
pub enum Command {
    /// Create a new project: oriondocs.toml and pages/, templates/, build/
    Init(Init),

    /// Create a new page under pages/
    New(New),

    /// Restore the built-in site template, CSS, and JS (existing files are renamed to .bak)
    Repair(Repair),

    /// Render pages/ into a statically deployable site, written to site_dir
    Build(Build),

    /// Preview this site locally: change one character and the browser refreshes itself
    #[command(
        disable_help_flag = true,
        disable_version_flag = true,
        help_template = HELP_TEMPLATE_BARE,
        override_usage = "oriondocs serve [OPTIONS]"
    )]
    Serve(Serve),
}

#[cfg(test)]
mod tests;
