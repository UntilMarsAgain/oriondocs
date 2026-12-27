use clap::Args;

use super::help::HELP_TEMPLATE_BARE;

/// `oriondocs build` — the whole site.
#[derive(Args, Debug)]
#[command(
    next_help_heading = "Options",
    disable_help_flag = true,
    disable_version_flag = true,
    help_template = HELP_TEMPLATE_BARE,
    override_usage = "oriondocs build [OPTIONS]"
)]
pub struct Build {
    /// Number of parallel rendering threads; 0 = use CPU core count, 1 = single-threaded
    #[arg(long, value_name = "N", default_value_t = 0)]
    pub jobs: usize,

    /// Kept for compatibility: `build` now always clears the target directory first
    /// (leaving the old site untouched on failure); this flag only lets old command
    /// lines keep parsing and does not change any behavior
    #[arg(long)]
    pub clean: bool,

    /// Fail if there are any broken links (non-zero exit code)
    #[arg(long)]
    pub strict: bool,

    /// Built-in mode: do not read the site's `template.html` / custom CSS / JS; use the built-in versions for everything
    #[arg(long)]
    pub builtin: bool,

    /// How to load the mermaid / math / syntax-highlighting frontend scripts: cdn (default, loaded from CDN), none (do not load).
    /// Corresponding assets are written into the HTML only when the page uses ::mermaid / ::math or contains code blocks.
    /// The syntax-highlighting JS is included along with themes (github light / dark, automatically choosing one based on system color scheme);
    /// styles added with `--css` come after the theme, so your own colors can override it.
    #[arg(
        long,
        value_name = "MODE",
        value_parser = ["cdn", "none"],
        default_value = "cdn",
        hide_possible_values = true
    )]
    pub external_script: String,

    /// Internal switch: allow clearing directories outside the project.
    ///
    /// Only used by `serve` — it outputs preview cache to the system temp directory. It is **not exposed** on
    /// the command line, so `oriondocs build --clean` can never delete anything outside the project.
    #[arg(skip)]
    pub allow_outside: bool,
}
