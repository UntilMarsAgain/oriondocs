use std::path::PathBuf;

use clap::Args;

use super::help::{HELP_TEMPLATE, HELP_TEMPLATE_BARE};

/// `oriondocs init` — create the project skeleton.
#[derive(Args, Debug)]
#[command(
    next_help_heading = "Options",
    disable_help_flag = true,
    disable_version_flag = true,
    help_template = HELP_TEMPLATE,
    override_usage = "oriondocs init [OPTIONS] [DIR]"
)]
pub struct Init {
    /// Project directory; uses the current directory if omitted
    #[arg(value_name = "DIR", help_heading = "Arguments")]
    pub dir: Option<PathBuf>,

    /// Site name (written to `site_name` in `oriondocs.toml`)
    #[arg(long, value_name = "NAME")]
    pub name: Option<String>,
}

/// `oriondocs new` — create a new page.
#[derive(Args, Debug)]
#[command(
    next_help_heading = "Options",
    disable_help_flag = true,
    disable_version_flag = true,
    help_template = HELP_TEMPLATE,
    override_usage = "oriondocs new [OPTIONS] <PAGE>"
)]
pub struct New {
    /// Page name; subdirectories like `guide/getting-started` are allowed and will be created automatically
    #[arg(value_name = "PAGE", help_heading = "Arguments")]
    pub name: String,

    /// Title of this page (defaults to the last segment of the page name)
    #[arg(short, long, value_name = "TITLE")]
    pub title: Option<String>,
}

/// `oriondocs repair` — restore the site template and three frontend assets to the built-in versions.
#[derive(Args, Debug)]
#[command(
    next_help_heading = "Options",
    disable_help_flag = true,
    disable_version_flag = true,
    help_template = HELP_TEMPLATE_BARE,
    override_usage = "oriondocs repair"
)]
pub struct Repair {}
