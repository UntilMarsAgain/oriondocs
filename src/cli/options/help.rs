/// Layout for top-level `--help`.
///
/// `{options}` / `{positionals}` / `{subcommands}` **do not include their own headings**
/// (`{all-args}` does, and that part is hardcoded in clap) — so the "Subcommands:" heading
/// has to be written manually.
///
/// Recheck this section when upgrading clap — the placeholders in the template are its internal convention.
pub(super) const TOP_HELP_TEMPLATE: &str = "\
{about-with-newline}
Usage: {usage}

{options}

Commands:
{subcommands}{after-help}";

/// Layout for subcommand `--help`: arguments first, options after, **no subcommands**.
///
/// None of those placeholders include a trailing newline, so the blank line between sections
/// has to be written in the template — and when `{positionals}` is empty (`build` / `serve`),
/// it produces two extra blank lines, so those commands need the template below.
pub(super) const HELP_TEMPLATE: &str = "\
{about-with-newline}
Usage: {usage}

{positionals}

{options}{after-help}";

/// Template for subcommands with no positional arguments (see [`HELP_TEMPLATE`] for why there must be two)
pub(super) const HELP_TEMPLATE_BARE: &str = "\
{about-with-newline}
Usage: {usage}

{options}{after-help}";

/// The final section of `--help`: how to write blocks.
///
/// Attached to `after_help` rather than printed separately in `main` — the output channel is **stdout**,
/// and stdout is where **artifacts** (HTML) go.
pub(super) const HELP_NOTE: &str = "\
Block content ends when indentation returns to the same or a shallower level:

    ::note title=\"Tip\"
      You can write **markdown** here, as well as [[internal links]].

Inline math uses $E = mc^2$; use a ::math block for multi-line math.

See OrionML's examples/ for all block names and examples; demo.orionml is a tour of the blocks.";
