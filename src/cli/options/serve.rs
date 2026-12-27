use clap::Args;

use super::help::HELP_TEMPLATE_BARE;

/// `oriondocs serve` — local preview.
///
/// There is no notion of a "single file": it outputs the **entire site** to a temporary directory.
#[derive(Args, Debug)]
#[command(
    next_help_heading = "Options",
    disable_help_flag = true,
    disable_version_flag = true,
    help_template = HELP_TEMPLATE_BARE,
    override_usage = "oriondocs serve [OPTIONS]"
)]
pub struct Serve {
    /// Port; defaults to 8888, automatically probes upward for a free port if occupied; set to 0 to let the system pick a free one
    #[arg(short, long, value_name = "PORT", default_value_t = 8888)]
    pub port: u16,

    /// Address to listen on. By default only localhost; use 0.0.0.0 so browsers outside the container can reach it
    #[arg(long, value_name = "ADDRESS", default_value = "127.0.0.1")]
    pub host: String,

    /// Built-in mode: do not read the site's `template.html` / custom CSS / JS; use the built-in versions for everything
    #[arg(long)]
    pub builtin: bool,
}
