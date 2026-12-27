//! End-to-end behavior of the **subcommands**: it runs the real binary ([`CARGO_BIN_EXE_oriondocs`]).
//!
//! Unit tests run functions; these run the **command line**: exit codes, which channel messages go to, and where files land.
//! Unit tests cannot see these three things, yet they are exactly what matters most on the command line.
//!
//! A project goes through one complete trip: `init` → `new` → `build`, without pre-populating directories in the test —
//! pre-populated directories only prove that "the files are already there".

use std::path::Path;
use std::process::{Command, Output};

/// Run `orionml` once with the subcommand and all arguments
fn orionml(at: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oriondocs"))
        .current_dir(at)
        .args(args)
        .output()
        .expect("can run itself")
}

/// Create a project root (a temporary directory). It starts **empty**; each test does its own init
fn empty_dir() -> tempfile::TempDir {
    tempfile::tempdir().expect("can create temp directory")
}

/// Create a project and return its root
fn init(dir: &Path) -> std::path::PathBuf {
    let root = dir.join("site");
    let out = orionml(dir, &["init", "site"]);
    assert!(out.status.success(), "init failed: {out:?}");
    root
}

/// The subprocess's **stdout** — by convention only artifacts go through this channel, so the assertions below use it as the criterion
fn stdout_of(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// The subprocess's **stderr** — logs, reports, and errors all go here (the same convention as "stdout only emits artifacts")
fn stderr_of(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// **One complete trip**: `init` → `new` → `build`; each step's output should land where it belongs.
///
/// The three work separately too, but this test verifies that they **connect**: if one step fails to hand something to the next,
/// the separate tests still pass while the whole path is broken
#[test]
fn init_new_build_is_a_whole_ride() {
    let dir = empty_dir();
    let root = init(dir.path());

    for path in [
        "oriondocs.toml",
        "pages/index.orionml",
        "templates/example.orionml",
        ".gitignore",
    ] {
        assert!(root.join(path).exists(), "missing {path}");
    }
    assert!(root.join("build").is_dir(), "missing build/");

    // `new` creates a page
    let out = orionml(&root, &["new", "guide/install"]);
    assert!(out.status.success(), "new failed: {}", stderr_of(&out));
    assert!(
        root.join("pages/guide/install.orionml").is_file(),
        "that page was not created"
    );

    // `build` produces the site
    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "build failed: {}", stderr_of(&out));
    assert!(
        root.join("build/index.html").is_file(),
        "home page was not produced"
    );
    assert!(
        root.join("build/guide/install/index.html").is_file(),
        "nested page was not produced"
    );
    // None of build's messages should go to stdout — that channel is reserved for artifacts
    assert_eq!(stdout_of(&out), "", "build should not write to stdout");
    assert!(stderr_of(&out).contains("build"), "{}", stderr_of(&out));
}

/// `index` in `oriondocs.toml` decides which page is the home page: the home page can have any name and live in a subdirectory,
/// yet it still lands at `index.html` at the site root; `oriondocs new`'s back-to-home link follows it too.
#[test]
fn a_configured_index_is_the_site_home() {
    let dir = empty_dir();
    let root = init(dir.path());

    std::fs::create_dir_all(root.join("pages/guide")).expect("can create directory");
    std::fs::rename(
        root.join("pages/index.orionml"),
        root.join("pages/guide/home.orionml"),
    )
    .expect("can move");
    let config = std::fs::read_to_string(root.join("oriondocs.toml")).expect("can read");
    std::fs::write(
        root.join("oriondocs.toml"),
        config.replace("index = \"index\"", "index = \"guide/home\""),
    )
    .expect("can write");

    let out = orionml(&root, &["new", "beta"]);
    assert!(out.status.success(), "new failed: {}", stderr_of(&out));
    let new_page = std::fs::read_to_string(root.join("pages/beta.orionml")).expect("can read");
    assert!(
        new_page.contains("[[guide/home|Back to home]]"),
        "{new_page}"
    );

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "build failed: {}", stderr_of(&out));
    assert!(
        root.join("build/index.html").is_file(),
        "home page was not produced"
    );
    assert!(
        !root.join("build/guide/home/index.html").exists(),
        "the home page should not produce another directory layer"
    );
    let home = std::fs::read_to_string(root.join("build/index.html")).expect("can read");
    assert!(
        home.contains("Welcome to OrionML"),
        "home page content is wrong: {home}"
    );
    let other = std::fs::read_to_string(root.join("build/beta/index.html")).expect("can read");
    assert!(
        other.contains(r#"href="../""#),
        "back-to-home link is wrong: {other}"
    );
}

/// `index` points to a nonexistent page: build should error during page scanning instead of silently falling back to the old `index`.
#[test]
fn a_configured_index_must_exist() {
    let dir = empty_dir();
    let root = init(dir.path());
    let config = std::fs::read_to_string(root.join("oriondocs.toml")).expect("can read");
    std::fs::write(
        root.join("oriondocs.toml"),
        config.replace("index = \"index\"", "index = \"missing-page\""),
    )
    .expect("can write");

    let out = orionml(&root, &["build"]);
    assert!(
        !out.status.success(),
        "a misconfigured index should make build fail"
    );
    let error = stderr_of(&out);
    assert!(error.contains("index"), "{error}");
    assert!(error.contains("missing-page"), "{error}");
}

/// Internal links are **recognized** (producing a real `href`), while unresolved ones **stay red links** (no invented URL).
///
/// This is the library's red-link semantics applied to a **real site**: the CLI has `pages/`, so "does this page exist?"
/// can be answered here — if it can be answered, it should be; unresolved links stay in place for someone to fill in
#[test]
fn a_page_links_to_another_one_and_a_missing_one_stays_red() {
    let dir = empty_dir();
    let root = init(dir.path());
    std::fs::write(
        root.join("pages/alpha.orionml"),
        "# alpha\n\nSee [[café]], and also see [[no-such-page]].\n",
    )
    .expect("can write");
    std::fs::write(root.join("pages/café.orionml"), "# café\n").expect("can write");

    let out = orionml(&root, &["build"]);
    assert!(out.status.success());
    let html = std::fs::read_to_string(root.join("build/alpha/index.html")).expect("can read");

    assert!(
        html.contains(r#"href="../caf%C3%A9/""#),
        "in-site link did not point to that page: {html}"
    );
    assert!(
        html.contains(r#"class="orionml-wikilink orionml-wikilink--missing""#),
        "the unresolved page should be a red link: {html}"
    );
    // Report each page and target that failed, one by one
    let report = stderr_of(&out);
    assert!(report.contains("alpha"), "{report}");
    assert!(report.contains("no-such-page"), "{report}");
}

/// Cross-site links configured in `[interwiki]` resolve without red-link reports and carry
/// the green interwiki class (not the external-link arrow class)
#[test]
fn interwiki_links_resolve_to_configured_sites() {
    let dir = empty_dir();
    let root = init(dir.path());
    let config = root.join("oriondocs.toml");
    let mut text = std::fs::read_to_string(&config).expect("can read");
    text.push_str("\n[interwiki]\nwikipedia = \"https://en.wikipedia.org/wiki/$1\"\n");
    std::fs::write(&config, text).expect("can write");
    std::fs::write(
        root.join("pages/alpha.orionml"),
        "# alpha\n\nSee [[wikipedia:Rust]] and [[wikipedia:Rust|Rust language]].\n",
    )
    .expect("can write");

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "build failed: {}", stderr_of(&out));
    let html = std::fs::read_to_string(root.join("build/alpha/index.html")).expect("can read");
    assert!(
        html.contains(
            r#"<a class="orionml-wikilink orionml-wikilink--interwiki" data-orionml-doc="wikipedia:Rust" href="https://en.wikipedia.org/wiki/Rust" data-orionml-interwiki="wikipedia" rel="noopener">"#
        ),
        "interwiki link attributes are wrong: {html}"
    );
    assert!(
        html.contains(">Rust language</a>"),
        "interwiki link display text is wrong: {html}"
    );
    assert!(
        !html.contains("orionml-wikilink--missing"),
        "interwiki link should not be a red link: {html}"
    );
    assert!(
        !html.contains("orionml-external"),
        "interwiki link should not have the external-link arrow class: {html}"
    );
    let css = std::fs::read_to_string(root.join("build/assets/site.css")).expect("can read");
    assert!(
        css.contains("orionml-wikilink--interwiki") && css.contains("--orionml-interwiki"),
        "missing green interwiki link style"
    );
}

/// The `.nojekyll` in the output is required: without it GitHub Pages runs Jekyll, and Jekyll **silently drops**
/// directories starting with `_` — pages under `pages/_drafts/` are generated but 404 after pushing, **with no error**.
#[test]
fn the_build_stops_github_pages_from_running_jekyll() {
    let dir = empty_dir();
    let root = init(dir.path());
    let draft = root.join("pages/_draft");
    std::fs::create_dir_all(&draft).expect("can create");
    std::fs::write(draft.join("some-page.orionml"), "# Draft\n").expect("can write");

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "{}", stderr_of(&out));
    assert!(
        root.join("build/.nojekyll").exists(),
        "missing .nojekyll: directories starting with _ will be dropped when pushed"
    );
    // And that page is indeed output (`.nojekyll` tells the server not to drop it, not orionml not to output it)
    assert!(root.join("build/_draft/some-page/index.html").exists());
}

/// A canonical is only emitted when `site_url` is configured, while **in-page links remain relative**
#[test]
fn site_url_gives_a_canonical_and_leaves_the_links_alone() {
    let dir = empty_dir();
    let root = init(dir.path());
    std::fs::write(
        root.join("pages/café.orionml"),
        "# café\n\nA one-sentence description\n\nSee [[thé]].\n",
    )
    .expect("can write");
    std::fs::write(root.join("pages/thé.orionml"), "# thé\n").expect("can write");

    // Without `base_url` configured: no canonical
    assert!(orionml(&root, &["build"]).status.success());
    let plain = std::fs::read_to_string(root.join("build/café/index.html")).expect("can read");
    assert!(!plain.contains("rel=\"canonical"), "{plain}");

    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("can read");
    std::fs::write(
        &config,
        text.replace(
            "site_description = \"\"",
            "site_description = \"A one-sentence description\"",
        )
        .replace(
            "site_name =",
            "base_url = \"https://x.github.io/repo\"\nsite_name =",
        ),
    )
    .expect("can modify");
    assert!(orionml(&root, &["build"]).status.success());

    let html = std::fs::read_to_string(root.join("build/café/index.html")).expect("can read");
    assert!(
        html.contains(r#"<link rel="canonical" href="https://x.github.io/repo/café/">"#),
        "{html}"
    );
    assert!(
        html.contains(r#"<meta name="description" content="A one-sentence description">"#),
        "{html}"
    );
    // In-page links remain relative — that is what lets the whole site live under a subpath
    assert!(
        html.contains(r#"href="../th%C3%A9/""#),
        "canonical should not make relative links absolute: {html}"
    );

    // The home page's canonical is the site root itself
    let home = std::fs::read_to_string(root.join("build/index.html")).expect("can read");
    assert!(
        home.contains(r#"<link rel="canonical" href="https://x.github.io/repo/">"#),
        "{home}"
    );
}

/// Addresses in the output must actually resolve — one missing `..` looks right but doesn't work when clicked
#[test]
fn every_link_in_the_built_site_points_at_a_page_that_exists() {
    let dir = empty_dir();
    let root = init(dir.path());
    // One page at each of three depths, plus one at the root
    for (at, body) in [
        ("beta", "# beta\n\nBack to [[index]].\n"),
        (
            "guide/getting-started",
            "# Getting Started\n\nSee [[manual]], see [[beta]].\n",
        ),
        (
            "guide/advanced/install",
            "# Install\n\nBack to [[getting-started]].\n",
        ),
        ("manual", "# Manual\n\nSee [[guide/advanced/install]].\n"),
    ] {
        let path = root.join(format!("pages/{at}.orionml"));
        std::fs::create_dir_all(path.parent().expect("has a parent")).expect("can create");
        std::fs::write(&path, body).expect("can write");
    }

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "{}", stderr_of(&out));

    // Treat each output page as if opened at its own address and resolve every link inside it
    for page in [
        "index",
        "beta",
        "guide/getting-started",
        "guide/advanced/install",
        "manual",
    ] {
        // The home page lands at the site root (`build/index.html`), not in the `build/index/` directory
        let at = if page == "index" {
            "build/index.html".to_string()
        } else {
            format!("build/{page}/index.html")
        };
        let html = std::fs::read_to_string(root.join(&at)).expect("can read");
        // The home page's address is the site root `/`; every other page is `/<key>/`
        let address = if page == "index" {
            String::from("/")
        } else {
            format!("/{page}/")
        };
        for target in links_in(&html) {
            // Links with a scheme (external), anchors, and mailto are not internal pages; not checked here
            if target.starts_with("http://")
                || target.starts_with("https://")
                || target.starts_with("mailto:")
                || target.starts_with('#')
            {
                continue;
            }
            let landed = normalize(&address, &target);
            // Styles and scripts land in `assets/`, which is verified by another pipeline
            if landed.starts_with("/assets/") {
                continue;
            }
            let exists = root.join(format!("build{landed}index.html")).exists();
            assert!(
                exists,
                "{target} in {address} resolved to {landed}, but there is no page there"
            );
        }
    }
}

/// All `href="…"` in a page (the internal relative addresses)
fn links_in(html: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find("href=\"") {
        rest = &rest[at + "href=\"".len()..];
        let Some(end) = rest.find('"') else { break };
        out.push(rest[..end].to_string());
        rest = &rest[end + 1..];
    }
    out
}

/// Where a relative address lands starting from `from` (a directory-style address starting and ending with `/`)
///
/// Written by hand rather than using a library: the rule is just "one `..` pops a segment, then concatenate", about ten lines,
/// and this is exactly the thing that **most deserves an independent implementation to compare against**
fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(byte) =
                u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or(""), 16)
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| value.to_string())
}

fn normalize(from: &str, target: &str) -> String {
    let target = percent_decode(target);
    let mut stack: Vec<&str> = from.split('/').filter(|one| !one.is_empty()).collect();
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                stack.pop();
            }
            other => stack.push(other),
        }
    }
    format!("/{}/", stack.join("/"))
}

/// `--strict` turns red links into a nonzero exit code — intended for CI
#[test]
fn strict_fails_the_build_when_a_link_goes_nowhere() {
    let dir = empty_dir();
    let root = init(dir.path());
    std::fs::write(
        root.join("pages/alpha.orionml"),
        "# alpha\n\n[[not-written-yet]]\n",
    )
    .expect("can write");

    assert!(
        orionml(&root, &["build"]).status.success(),
        "should not fail by default"
    );

    let out = orionml(&root, &["build", "--strict"]);
    assert!(
        !out.status.success(),
        "under --strict a red link should make build fail"
    );
    assert!(
        stderr_of(&out).contains("broken links"),
        "{}",
        stderr_of(&out)
    );
}

/// Running build in a directory that is not a project should say "this is not a project" and point to init
#[test]
fn build_outside_a_project_says_so_and_points_at_init() {
    let dir = empty_dir();
    let out = orionml(dir.path(), &["build"]);

    assert!(!out.status.success());
    let message = stderr_of(&out);
    assert!(message.contains("not an oriondocs project"), "{message}");
    assert!(message.contains("oriondocs init"), "{message}");
}

/// Page names may not escape upward: `../escape` must be **rejected immediately** with a clear page-name error —
/// rather than creating a file outside `pages/` (that is no longer "creating a page")
#[test]
fn new_refuses_to_climb_out_of_pages() {
    let dir = empty_dir();
    let root = init(dir.path());

    let out = orionml(&root, &["new", "../escape"]);
    assert!(!out.status.success(), "page name must not escape pages/");
    assert!(stderr_of(&out).contains("page name"), "{}", stderr_of(&out));
}

/// With no subcommand, print help and **succeed** — that means "don't know what to type yet", not "misuse".
/// Help goes to stderr: `oriondocs > output.html` should produce an empty file, not a page of help.
#[test]
fn a_bare_invocation_prints_the_help() {
    let dir = empty_dir();
    let out = orionml(dir.path(), &[]);

    assert!(out.status.success());
    assert_eq!(stdout_of(&out), "");
    assert!(stderr_of(&out).contains("Commands"), "{}", stderr_of(&out));
}

/// A mistyped subcommand should report in plain language with "did you mean ..."
#[test]
fn an_unknown_subcommand_is_a_usage_error() {
    let dir = empty_dir();
    let out = orionml(dir.path(), &["buidl"]);

    assert_eq!(out.status.code(), Some(2), "usage error exits with code 2");
    assert!(stderr_of(&out).contains("buidl"), "{}", stderr_of(&out));
}

/// `serve` should also say so in a non-project directory — like build, it looks for the project first
#[test]
fn serve_outside_a_project_says_so() {
    let dir = empty_dir();
    let out = orionml(dir.path(), &["serve"]);

    assert!(!out.status.success());
    assert!(
        stderr_of(&out).contains("not an oriondocs project"),
        "{}",
        stderr_of(&out)
    );
}

/// Override directory: after build, copy everything in `override/` into the output as-is, overwriting duplicates
#[test]
fn the_override_directory_is_copied_after_build() {
    let dir = empty_dir();
    let root = init(dir.path());

    // `override_dir` is commented out in the skeleton — to use the override layer you must write it yourself
    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("can read");
    std::fs::write(&config, format!("{text}\noverride_dir = \"override\"\n")).expect("can modify");

    std::fs::create_dir_all(root.join("override")).expect("can create");
    std::fs::write(
        root.join("override/CNAME"),
        "example.com
",
    )
    .expect("can write");
    std::fs::write(
        root.join("override/robots.txt"),
        "User-agent: *
Disallow: /private/
",
    )
    .expect("can write");
    std::fs::write(
        root.join("override/index.html"),
        "<h1>Custom home page</h1>
",
    )
    .expect("can write");

    assert!(orionml(&root, &["build"]).status.success());
    assert_eq!(
        std::fs::read_to_string(root.join("build/CNAME"))
            .expect("can read")
            .trim(),
        "example.com"
    );
    assert!(
        std::fs::read_to_string(root.join("build/robots.txt"))
            .expect("can read")
            .contains("Disallow: /private/")
    );
    assert_eq!(
        std::fs::read_to_string(root.join("build/index.html"))
            .expect("can read")
            .trim(),
        "<h1>Custom home page</h1>"
    );

    // A different configured name works too
    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("can read");
    std::fs::write(
        &config,
        text.replace(
            "override_dir = \"override\"",
            "override_dir = \"my-override\"",
        ),
    )
    .expect("can modify");
    std::fs::create_dir_all(root.join("my-override")).expect("can create");
    std::fs::write(
        root.join("my-override/test.txt"),
        "custom-override
",
    )
    .expect("can write");

    assert!(orionml(&root, &["build"]).status.success());
    assert_eq!(
        std::fs::read_to_string(root.join("build/test.txt"))
            .expect("can read")
            .trim(),
        "custom-override"
    );
}

/// Symlinks in the override are not followed: the output root is a directory served directly over HTTP
#[cfg(unix)]
#[test]
fn a_symlink_in_the_override_is_not_copied() {
    let dir = empty_dir();
    let root = init(dir.path());
    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("can read");
    std::fs::write(&config, format!("{text}\noverride_dir = \"override\"\n")).expect("can modify");

    std::fs::create_dir_all(root.join("override")).expect("can create");
    std::fs::write(dir.path().join("secret.txt"), "must not enter output").expect("can write");
    std::os::unix::fs::symlink(
        dir.path().join("secret.txt"),
        root.join("override/leak.txt"),
    )
    .expect("can create symlink");

    assert!(orionml(&root, &["build"]).status.success());
    assert!(
        !root.join("build/leak.txt").exists(),
        "symlinks in the override should not be copied into output"
    );
}

/// The little icon in the tab: `favicon = "…"` emits `<link rel="icon">` when configured, and copies that file
/// into `assets/`. **Binary formats (`.png` / `.ico` / `.gif`) are the key point here** —
/// that is the most common favicon form, and reading it as text would fail build because it's "not valid UTF-8",
/// making the most common usage unusable.
#[test]
fn a_binary_favicon_is_copied_and_linked() {
    let dir = empty_dir();
    let root = init(dir.path());

    // A real 1×1 PNG: the content is **binary**; reading as UTF-8 necessarily fails
    const PNG: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    std::fs::create_dir_all(root.join("assets")).expect("can create");
    std::fs::write(root.join("assets/icon.png"), PNG).expect("can write");

    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("can read");
    std::fs::write(
        &config,
        text.replace(
            "favicon = \"assets/logo.svg\"",
            "favicon = \"assets/icon.png\"",
        ),
    )
    .expect("can modify");

    // Previously this failed with "stream did not contain valid UTF-8"
    let out = orionml(&root, &["build"]);
    assert!(
        out.status.success(),
        "binary favicon should build: {}",
        stderr_of(&out)
    );

    // The file is copied into `assets/` **byte for byte**
    let copied = std::fs::read(root.join("build/assets/icon.png")).expect("can read");
    assert_eq!(copied, PNG, "copied bytes should match the source file");

    // Every page carries that `<link>`, with the address counted correctly for its depth
    let home = std::fs::read_to_string(root.join("build/index.html")).expect("can read");
    assert!(
        home.contains(r#"<link rel="icon" href="assets/icon.png">"#),
        "{home}"
    );

    // Deep page: the address must go up enough levels (one short and the icon 404s while the page still builds with no error)
    assert!(orionml(&root, &["new", "guide/install"]).status.success());
    assert!(orionml(&root, &["build"]).status.success());
    let deep =
        std::fs::read_to_string(root.join("build/guide/install/index.html")).expect("can read");
    assert!(
        deep.contains(r#"<link rel="icon" href="../../assets/icon.png">"#),
        "deep page icon address must count levels correctly: {deep}"
    );
}

/// Without `favicon` there is no `<link>` — the browser draws its own, not an empty icon
#[test]
fn without_a_favicon_there_is_no_icon_link() {
    let dir = empty_dir();
    let root = init(dir.path());
    // The skeleton configures favicon — remove it to verify "not shown when not provided"
    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("can read");
    std::fs::write(&config, text.replace("favicon = \"assets/logo.svg\"\n", ""))
        .expect("can modify");
    assert!(orionml(&root, &["build"]).status.success());
    let home = std::fs::read_to_string(root.join("build/index.html")).expect("can read");
    assert!(!home.contains("rel=\"icon\""), "{home}");
}

/// A configured favicon that cannot be read is an **error** — it's a typo, and an unreadable tiny icon would just silently make
/// the browser draw a default.
#[test]
fn a_favicon_that_cannot_be_read_is_refused() {
    let dir = empty_dir();
    let root = init(dir.path());
    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("can read");
    std::fs::write(
        &config,
        text.replace(
            "favicon = \"assets/logo.svg\"",
            "favicon = \"assets/missing-icon.png\"",
        ),
    )
    .expect("can modify");

    let out = orionml(&root, &["build"]);
    assert!(!out.status.success(), "unreadable favicon should error");
    let message = stderr_of(&out);
    assert!(message.contains("favicon"), "{message}");
}

/// A favicon filename that collides with a built-in site asset must be **refused**, not silently override `orionml.css` / `orionml.js`
#[test]
fn a_favicon_may_not_take_over_a_built_in_asset() {
    let dir = empty_dir();
    let root = init(dir.path());
    std::fs::create_dir(root.join("other")).expect("can create");
    std::fs::write(root.join("other/orionml.js"), "body { color: red; }").expect("can write");

    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("can read");
    std::fs::write(
        &config,
        text.replace(
            "favicon = \"assets/logo.svg\"",
            "favicon = \"other/orionml.js\"",
        ),
    )
    .expect("can modify");

    let out = orionml(&root, &["build"]);
    assert!(
        !out.status.success(),
        "asset with the same name should be rejected"
    );
    let message = stderr_of(&out);
    assert!(message.contains("refusing to overwrite"), "{message}");
    assert!(message.contains("orionml.js"), "{message}");
}

/// A favicon and logo pointing to the same file is reasonable: the second copy has identical content, so it should not report a duplicate name
#[test]
fn a_favicon_and_logo_may_share_one_file() {
    let dir = empty_dir();
    let root = init(dir.path());
    std::fs::create_dir_all(root.join("assets")).expect("can create");
    std::fs::write(root.join("assets/icon.svg"), "<svg/>").expect("can write");

    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("can read");
    let text = text
        .replace(
            "favicon = \"assets/logo.svg\"",
            "favicon = \"assets/icon.svg\"",
        )
        .replace("logo = \"assets/logo.svg\"", "logo = \"assets/icon.svg\"");
    std::fs::write(&config, text).expect("can modify");

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "{}", stderr_of(&out));
    let home = std::fs::read_to_string(root.join("build/index.html")).expect("can read");
    assert!(
        home.contains(r#"<link rel="icon" href="assets/icon.svg">"#),
        "{home}"
    );
    assert!(
        home.contains(r#"<img class="orionml-bar__logo" src="assets/icon.svg" alt="">"#),
        "{home}"
    );
}

/// The icon **next to** the site name in the top bar (`logo`): copied into `assets/`, carried on every page,
/// with the address counted correctly for depth. **Separate from favicon** — so each can be configured and disabled independently.
#[test]
fn a_logo_lands_next_to_the_site_name() {
    let dir = empty_dir();
    let root = init(dir.path());

    std::fs::create_dir_all(root.join("assets")).expect("can create");
    std::fs::write(root.join("assets/logo.svg"), "<svg/>").expect("can write");

    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("can read");
    // The skeleton configures both favicon and logo; this test keeps only the logo
    std::fs::write(&config, text.replace("favicon = \"assets/logo.svg\"\n", ""))
        .expect("can modify");

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "{}", stderr_of(&out));
    assert!(
        root.join("build/assets/logo.svg").is_file(),
        "logo should be copied into assets"
    );

    let home = std::fs::read_to_string(root.join("build/index.html")).expect("can read");
    // logo and favicon are two things: with only logo configured, the icon is in the top bar and the tab has no link
    assert!(
        home.contains(r#"<img class="orionml-bar__logo" src="assets/logo.svg" alt="">"#),
        "top bar should have that icon: {home}"
    );
    assert!(
        !home.contains("rel=\"icon\""),
        "without favicon there should be no such link: {home}"
    );

    // On deep pages the address must count the levels correctly
    assert!(orionml(&root, &["new", "guide/install"]).status.success());
    assert!(orionml(&root, &["build"]).status.success());
    let deep =
        std::fs::read_to_string(root.join("build/guide/install/index.html")).expect("can read");
    assert!(
        deep.contains(r#"<img class="orionml-bar__logo" src="../../assets/logo.svg" alt="">"#),
        "deep page icon address must count levels correctly: {deep}"
    );
}

/// `logo` and `favicon` pointing to the same image — a common setup; both must be present and independent
#[test]
fn logo_and_favicon_can_point_at_the_same_file() {
    let dir = empty_dir();
    let root = init(dir.path());

    std::fs::create_dir_all(root.join("assets")).expect("can create");
    std::fs::write(root.join("assets/icon.svg"), "<svg/>").expect("can write");

    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("can read");
    std::fs::write(
        &config,
        text.replace(
            "favicon = \"assets/logo.svg\"",
            "favicon = \"assets/icon.svg\"",
        )
        .replace("logo = \"assets/logo.svg\"", "logo = \"assets/icon.svg\""),
    )
    .expect("can modify");

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "{}", stderr_of(&out));
    let home = std::fs::read_to_string(root.join("build/index.html")).expect("can read");
    assert!(
        home.contains(r#"<link rel="icon" href="assets/icon.svg">"#),
        "{home}"
    );
    assert!(
        home.contains(r#"<img class="orionml-bar__logo" src="assets/icon.svg" alt="">"#),
        "{home}"
    );
}

/// Without `logo` there is no `<img>` — the top bar just lacks it; the site name stays
#[test]
fn without_a_logo_the_title_still_shows() {
    let dir = empty_dir();
    let root = init(dir.path());
    // The skeleton configures logo — remove it to verify "not shown when not provided"
    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("can read");
    std::fs::write(&config, text.replace("logo = \"assets/logo.svg\"\n", "")).expect("can modify");
    assert!(orionml(&root, &["build"]).status.success());
    let home = std::fs::read_to_string(root.join("build/index.html")).expect("can read");
    assert!(
        !home.contains("orionml-bar__logo"),
        "should not have that icon out of nowhere: {home}"
    );
    assert!(
        home.contains("orionml-bar__title"),
        "site name stays the same: {home}"
    );
}

/// `-C, --dir`: **can work from outside the project** — finding the project, creating pages, and producing output all start from it,
/// not from the directory where the process currently sits
#[test]
fn the_workdir_flag_lets_you_work_from_outside_the_project() {
    let dir = empty_dir();
    let root = init(dir.path());
    // The process deliberately stays outside the project: without `-C`, not even `oriondocs.toml` would be found here
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir(&elsewhere).expect("can create elsewhere");
    let at = root.display().to_string();

    let out = orionml(&elsewhere, &["-C", &at, "new", "alpha"]);
    assert!(out.status.success(), "new failed: {}", stderr_of(&out));
    assert!(
        root.join("pages/alpha.orionml").is_file(),
        "that page should land in the project"
    );
    assert!(
        !elsewhere.join("pages").exists(),
        "should not land in the process's current directory"
    );

    let out = orionml(&elsewhere, &["-C", &at, "build"]);
    assert!(out.status.success(), "build failed: {}", stderr_of(&out));
    assert!(
        root.join("build/index.html").is_file(),
        "output should land in the project"
    );
    assert!(
        !elsewhere.join("build").exists(),
        "output should not appear elsewhere"
    );
}

/// If the directory can't be entered, say **immediately** which directory — don't let every later path report "cannot find oriondocs.toml"
#[test]
fn the_workdir_flag_says_so_when_the_directory_is_not_there() {
    let dir = empty_dir();
    let out = orionml(dir.path(), &["-C", "no-such-directory", "build"]);
    assert!(!out.status.success(), "failure to enter should fail");
    let message = stderr_of(&out);
    assert!(message.contains("no-such-directory"), "{message}");
    assert!(
        !message.contains("oriondocs.toml"),
        "should not reach the find-project step yet: {message}"
    );
}

/// `-C` and the `[dir]` after `init` are **two different things**: one says where you stand, the other where to create,
/// and the latter is resolved relative to the former — `oriondocs -C somewhere init subsite` is `somewhere/subsite`
#[test]
fn init_builds_into_the_workdir_rather_than_the_process_dir() {
    let dir = empty_dir();
    let base = dir.path().join("somewhere");
    std::fs::create_dir(&base).expect("can create somewhere");
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir(&elsewhere).expect("can create elsewhere");

    let at = base.display().to_string();
    let out = orionml(&elsewhere, &["-C", &at, "init", "subsite"]);
    assert!(out.status.success(), "init failed: {}", stderr_of(&out));
    assert!(
        base.join("subsite/oriondocs.toml").is_file(),
        "should be created in the -C directory"
    );
    assert!(
        !elsewhere.join("subsite").exists(),
        "should not be created in the process's current directory"
    );
}

/// `--jobs` is only parallelism and must not change the output: the same project built with 1 and 4 threads is byte-for-byte identical
#[test]
fn jobs_do_not_change_the_output() {
    use std::collections::BTreeMap;

    fn snapshot(dir: &Path) -> BTreeMap<String, Vec<u8>> {
        let mut out = BTreeMap::new();
        let mut queue = vec![dir.to_path_buf()];
        while let Some(path) = queue.pop() {
            for entry in std::fs::read_dir(&path).expect("can read directory") {
                let entry = entry.expect("can read entry");
                let path = entry.path();
                if path.is_dir() {
                    queue.push(path);
                } else {
                    let key = path
                        .strip_prefix(dir)
                        .expect("within output")
                        .to_string_lossy()
                        .into_owned();
                    let bytes = std::fs::read(&path).expect("can read file");
                    let normalized = if key.ends_with(".html") {
                        let text = String::from_utf8_lossy(&bytes).into_owned();
                        if let (Some(start), Some(end)) = (
                            text.find("<script id=\"orionml-env\""),
                            text.find("</script>"),
                        ) {
                            let mut merged = String::new();
                            merged.push_str(&text[..start]);
                            merged.push_str("<script id=\"orionml-env\"></script>");
                            merged.push_str(&text[end + "</script>".len()..]);
                            merged.into_bytes()
                        } else {
                            bytes
                        }
                    } else {
                        bytes
                    };
                    out.insert(key, normalized);
                }
            }
        }
        out
    }

    let dir = empty_dir();
    let root = init(dir.path());
    for index in 0..8 {
        std::fs::write(
            root.join(format!("pages/page{index}.orionml")),
            format!("# Page {index}\n\n::note:\n  Body of page {index}.\n\n::css:\n  .p{index} {{ color: red; }}\n"),
        )
        .expect("can write");
    }

    assert!(orionml(&root, &["build", "--jobs", "1"]).status.success());
    let one = snapshot(&root.join("build"));
    assert!(orionml(&root, &["build", "--jobs", "4"]).status.success());
    let four = snapshot(&root.join("build"));
    assert_eq!(
        one, four,
        "parallel and single-threaded outputs should be identical"
    );
}

/// `--clean` must not delete outside the project: `build_dir = "../victim"` must error before deleting anything
#[test]
fn clean_refuses_a_build_dir_outside_the_project() {
    let dir = empty_dir();
    let root = init(dir.path());
    let victim = dir.path().join("victim");
    std::fs::create_dir_all(&victim).expect("can create");
    std::fs::write(victim.join("keep.txt"), "important file").expect("can write");

    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("can read");
    std::fs::write(
        &config,
        text.replace("build_dir = \"build\"", "build_dir = \"../victim\""),
    )
    .expect("can modify");

    let out = orionml(&root, &["build", "--clean"]);
    assert!(!out.status.success(), "should reject: {out:?}");
    let stderr = stderr_of(&out);
    assert!(
        stderr.contains("site_dir") || stderr.contains("project"),
        "{stderr}"
    );
    assert!(
        victim.join("keep.txt").is_file(),
        "a directory outside the project should not be cleaned: {}",
        victim.display()
    );
}

/// On build failure the old site must not be replaced: output to a temp directory first, rename only after everything succeeds.
#[test]
fn a_failed_build_leaves_the_previous_site_untouched() {
    let dir = empty_dir();
    let root = init(dir.path());
    assert!(orionml(&root, &["build"]).status.success());

    let before = std::fs::read_to_string(root.join("build/index.html")).expect("can read");
    // Not valid UTF-8: reading this page fails the entire build
    std::fs::write(root.join("pages/broken-page.orionml"), [0xff, 0xfe, 0xfd]).expect("can write");

    let out = orionml(&root, &["build"]);
    assert!(!out.status.success(), "should fail: {out:?}");

    let after = std::fs::read_to_string(root.join("build/index.html")).expect("can read");
    assert_eq!(
        before, after,
        "a failed build should not touch the old site"
    );
    assert!(!root.join("build/broken-page/index.html").exists());
    let stray: Vec<String> = std::fs::read_dir(&root)
        .expect("can read project root")
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(".build.orionml-"))
        .collect();
    assert!(
        stray.is_empty(),
        "temp/backup directories should not remain in the project: {stray:?}"
    );
}

/// `build` is a **full directory replacement**: files left from last time that aren't generated this time must not remain in output
#[test]
fn a_rebuild_replaces_the_whole_site_dir() {
    let dir = empty_dir();
    let root = init(dir.path());
    assert!(orionml(&root, &["build"]).status.success());

    std::fs::write(root.join("build/old-file.txt"), "previous version").expect("can write");
    assert!(orionml(&root, &["build"]).status.success());
    assert!(
        !root.join("build/old-file.txt").exists(),
        "files not in this build's output should disappear"
    );
}

/// `::css` goes into the page-wide `<style>` and is deduplicated by content; `::js` is still linked externally as `assets/orionml-<hash>.js`.
#[test]
fn custom_css_is_inlined_once_and_js_is_extracted() {
    let dir = empty_dir();
    let root = init(dir.path());

    // Home page has two identical ::css blocks, plus one ::js
    std::fs::write(
        root.join("pages/index.orionml"),
        "# Home\n\n::css:\n  .custom { color: red; }\n\n::css:\n  .custom { color: red; }\n\n::js:\n  console.log(1);\n",
    )
    .expect("can write");

    // A nested page references the same ::css
    std::fs::create_dir_all(root.join("pages/guide")).expect("can create directory");
    std::fs::write(
        root.join("pages/guide/page.orionml"),
        "# Another Page\n\n::css:\n  .custom { color: red; }\n",
    )
    .expect("can write");

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "build failed: {}", stderr_of(&out));

    // Only one js asset file remains (`orionml.js` is the default script and doesn't count)
    let mut extracted: Vec<String> = std::fs::read_dir(root.join("build/assets"))
        .expect("has an assets directory")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("orionml-") && name != "orionml.js")
        .collect();
    extracted.sort();
    assert_eq!(
        extracted.len(),
        1,
        "there should be only one js: {extracted:?}"
    );

    // The home page's ::css goes into <style> in head; duplicate content appears only once
    let index = std::fs::read_to_string(root.join("build/index.html")).expect("can read");
    assert!(!index.contains("href=\"assets/orionml-"), "{index}");
    assert!(index.contains("src=\"assets/orionml-"), "{index}");
    assert_eq!(
        index.matches(".custom { color: red; }").count(),
        1,
        "duplicate ::css should appear only once: {index}"
    );

    // Nested page also puts its styles in its own head
    let nested =
        std::fs::read_to_string(root.join("build/guide/page/index.html")).expect("can read");
    assert!(nested.contains(".custom { color: red; }"), "{nested}");
}

/// `::css` / `::js` inside tabs in site mode only generate static files and placeholders,
/// without requesting any endpoint — the output is still a self-contained static directory that can be copied away.
#[test]
fn deferred_tab_assets_build_as_static_files() {
    let dir = empty_dir();
    let root = init(dir.path());
    std::fs::write(
        root.join("pages/index.orionml"),
        "# Home\n\n::tabs default=1:\n  [North]\n    ::css:\n      .north-only { color: red; }\n    ::js:\n      console.log(\"north\");\n  [South]\n    ::css:\n      .south-only { color: blue; }\n",
    )
    .expect("can write");

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "build failed: {}", stderr_of(&out));

    let html = std::fs::read_to_string(root.join("build/index.html")).expect("can read");
    assert!(html.contains(r#"data-orionml-group="tabs-1""#), "{html}");
    assert!(html.contains(r#"data-orionml-asset="css""#), "{html}");
    assert!(html.contains(r#"data-orionml-asset="js""#), "{html}");
    assert!(html.contains(r#"data-orionml-value="0""#), "{html}");
    assert!(html.contains(r#"data-orionml-value="1""#), "{html}");
    assert!(html.contains(r#"data-orionml-version="0.1.0""#), "{html}");
    assert!(
        html.contains("data-orionml-href=\"assets/orionml-"),
        "{html}"
    );
    // External-link mode doesn't stuff dynamic content into the page
    assert!(!html.contains(".north-only"), "{html}");
    assert!(!html.contains(".south-only"), "{html}");

    // Both CSS files and the one JS file are actually written into static assets/
    let assets = root.join("build/assets");
    let mut css = 0;
    let mut js = 0;
    for entry in std::fs::read_dir(&assets)
        .expect("can read")
        .filter_map(Result::ok)
    {
        let path = entry.path();
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        if text.contains(".north-only") || text.contains(".south-only") {
            css += 1;
        }
        if text.contains("console.log(\"north\")") {
            js += 1;
        }
    }
    assert_eq!(css, 2, "both panel CSS files should be written");
    assert_eq!(js, 1, "panel script should be written");
}

/// Title comes from the heading structure in the render report: indented `#` counts too, no longer relying on column-start scanning
#[test]
fn an_indented_heading_becomes_the_page_title() {
    let dir = empty_dir();
    let root = init(dir.path());
    std::fs::write(
        root.join("pages/alpha.orionml"),
        "   # Indented Title\n\nBody text\n",
    )
    .expect("can write");
    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "build failed: {}", stderr_of(&out));
    let html = std::fs::read_to_string(root.join("build/alpha/index.html")).expect("can read");
    assert!(html.contains("<title>Indented Title"), "{html}");
    assert!(html.contains("<h1"), "{html}");
}

/// Block problems in the report come from the render site, not by counting class names in HTML — `template--problem`
/// written in code/body text must not be counted as a problem
#[test]
fn code_that_looks_like_a_problem_box_is_not_counted() {
    let dir = empty_dir();
    let root = init(dir.path());
    std::fs::write(
        root.join("pages/alpha.orionml"),
        "Body text mentions template--problem.\n\n```html\n<div class=\"orionml-template--unknown\">x</div>\n```\n",
    )
    .expect("can write");
    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "build failed: {}", stderr_of(&out));
    let report = stderr_of(&out);
    assert!(!report.contains("problems with blocks"), "{report}");
    assert!(
        report.contains("No broken links and no block problems."),
        "{report}"
    );
}

/// The `pages_dir` in config is itself a symlink pointing outside the project: refuse before reading any page
#[test]
fn a_symlinked_pages_dir_is_refused() {
    let dir = empty_dir();
    let root = init(dir.path());
    std::fs::rename(root.join("pages"), root.join("real-pages")).expect("can move");
    std::os::unix::fs::symlink(root.join("real-pages"), root.join("pages"))
        .expect("can create symlink");

    let out = orionml(&root, &["build"]);
    assert!(!out.status.success(), "should reject: {out:?}");
    let message = stderr_of(&out);
    assert!(message.contains("pages_dir"), "{message}");
    assert!(message.contains("symlink"), "{message}");
    assert!(
        !root.join("build/index.html").is_file(),
        "site should not be produced"
    );
}

/// Absolute paths likewise cannot lead the build outside the project
#[test]
fn an_absolute_config_path_is_refused() {
    let dir = empty_dir();
    let root = init(dir.path());
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(&outside).expect("can create");
    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("can read");
    std::fs::write(
        &config,
        text.replace(
            "build_dir = \"build\"",
            &format!("build_dir = \"{}\"", outside.display()),
        ),
    )
    .expect("can modify");

    let out = orionml(&root, &["build"]);
    assert!(!out.status.success(), "should reject: {out:?}");
    let message = stderr_of(&out);
    assert!(message.contains("build_dir"), "{message}");
    assert!(message.contains("absolute path"), "{message}");
    assert!(
        !outside.join("index.html").exists(),
        "should not write outside the project"
    );
}

/// `oriondocs new` page names may include subdirectories, but if that level is a symlink, files must not be written outside the project
#[test]
fn new_refuses_a_symlinked_subdirectory() {
    let dir = empty_dir();
    let root = init(dir.path());
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(&outside).expect("can create");
    std::os::unix::fs::symlink(&outside, root.join("pages/link")).expect("can create symlink");

    let out = orionml(&root, &["new", "link/new-page"]);
    assert!(!out.status.success(), "should reject: {out:?}");
    let message = stderr_of(&out);
    assert!(message.contains("symlink"), "{message}");
    assert!(
        !outside.join("new-page.orionml").exists(),
        "should not write outside the project"
    );
}

/// Extra CSS in config is also within the run-directory boundary — never read anything outside the project
#[test]
fn extra_css_outside_the_project_is_refused() {
    let dir = empty_dir();
    let root = init(dir.path());
    let outside = dir.path().join("outside.css");
    std::fs::write(&outside, "body { color: red }").expect("can write");
    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("can read");
    std::fs::write(
        &config,
        format!("{text}\nextra_css = [\"../outside.css\"]\n"),
    )
    .expect("can modify");

    let out = orionml(&root, &["build"]);
    assert!(!out.status.success(), "should reject: {out:?}");
    let message = stderr_of(&out);
    assert!(message.contains("extra_css[0]"), "{message}");
    assert!(message.contains(".."), "{message}");
}

/// Even `oriondocs.toml` itself cannot be a symlink leading outside the project
#[test]
fn a_symlinked_config_file_is_refused() {
    let dir = empty_dir();
    let root = init(dir.path());
    let outside = dir.path().join("outside.toml");
    std::fs::rename(root.join("oriondocs.toml"), &outside).expect("can move");
    std::os::unix::fs::symlink(&outside, root.join("oriondocs.toml")).expect("can create symlink");

    let out = orionml(&root, &["build"]);
    assert!(!out.status.success(), "should reject: {out:?}");
    let message = stderr_of(&out);
    assert!(message.contains("symlink"), "{message}");
}

/// Change footer in `oriondocs.toml`, keeping all other content as-is
fn set_footer(root: &Path, footer: &str) {
    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("can read");
    let escaped = footer
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n");
    let mut changed = String::new();
    for line in text.lines() {
        if line.starts_with("footer = ") {
            changed.push_str(&format!("footer = \"{escaped}\""));
        } else {
            changed.push_str(line);
        }
        changed.push('\n');
    }
    std::fs::write(config, changed).expect("can modify");
}

/// footer allows inline Markdown; the rendered result must not be wrapped in another `<p>`
#[test]
fn footer_markdown_is_rendered_inline() {
    let dir = empty_dir();
    let root = init(dir.path());
    set_footer(&root, "Footer **bold**");

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "build failed: {}", stderr_of(&out));
    let html = std::fs::read_to_string(root.join("build/index.html")).expect("can read");
    assert!(
        html.contains("orionml-foot__text\">Footer <strong>bold</strong></span>"),
        "footer is not rendered inline: {html}"
    );
    assert!(
        !html.contains("orionml-foot__text\"><p>"),
        "footer should not wrap another paragraph: {html}"
    );
}

/// Key constraint for footer: accepts only inline results; block content must be refused
#[test]
fn a_block_footer_is_refused() {
    let dir = empty_dir();
    let root = init(dir.path());
    set_footer(&root, "Footer\n::element tag=div:\n  block");

    let out = orionml(&root, &["build"]);
    assert!(!out.status.success(), "should reject: {out:?}");
    let message = stderr_of(&out);
    assert!(
        message.contains("footer only supports inline content"),
        "{message}"
    );
}

/// Internal links in footer also use the project resolver, with addresses computed for the current page's depth
#[test]
fn footer_internal_links_use_the_page_resolver() {
    let dir = empty_dir();
    let root = init(dir.path());
    let new = orionml(&root, &["new", "guide/install"]);
    assert!(new.status.success(), "new failed: {}", stderr_of(&new));
    set_footer(&root, "Go to [[index]]");

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "build failed: {}", stderr_of(&out));
    let home = std::fs::read_to_string(root.join("build/index.html")).expect("can read");
    assert!(
        home.contains(
            "orionml-foot__text\">Go to <a class=\"orionml-wikilink\" data-orionml-doc=\"index\" href=\"./\""
        ),
        "home page footer link is wrong: {home}"
    );
    let nested =
        std::fs::read_to_string(root.join("build/guide/install/index.html")).expect("can read");
    assert!(
        nested.contains("orionml-foot__text\">Go to <a class=\"orionml-wikilink\" data-orionml-doc=\"index\" href=\"../../\""),
        "nested page footer link is wrong: {nested}"
    );
    assert!(!home.contains("orionml-wikilink--missing"), "{home}");
}

/// Unrecognized internal links in footer also go into the build report
#[test]
fn a_missing_footer_link_is_reported() {
    let dir = empty_dir();
    let root = init(dir.path());
    set_footer(&root, "Go to [[missing-page]]");

    let out = orionml(&root, &["build"]);
    assert!(
        out.status.success(),
        "normal build should not fail because of red links: {}",
        stderr_of(&out)
    );
    let message = stderr_of(&out);
    assert!(message.contains("1 broken links"), "{message}");
    assert!(message.contains("footer → [[missing-page]]"), "{message}");
}

/// Footer resolution must include project templates: inline templates may also come from templates/
#[test]
fn footer_can_use_a_project_template() {
    let dir = empty_dir();
    let root = init(dir.path());
    std::fs::write(
        root.join("templates/mark.orionml"),
        "::element tag=span class=orionml-foot-mark inline=on:\n  From template\n",
    )
    .expect("can write template");
    set_footer(&root, "::mark:");

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "build failed: {}", stderr_of(&out));
    let home = std::fs::read_to_string(root.join("build/index.html")).expect("can read");
    assert!(home.contains("orionml-foot-mark"), "{home}");
    assert!(home.contains("From template"), "{home}");
    let footer = home.split_once("orionml-foot__text").expect("has footer").1;
    assert!(!footer.contains("template--unknown"), "{footer}");
}

/// A site can replace its shell template and three frontend assets; `--builtin` fully reverts to the built-in versions.
#[test]
fn a_site_can_replace_its_shell_and_frontend_assets() {
    let dir = empty_dir();
    let root = init(dir.path());

    std::fs::write(
        root.join("template.html"),
        r#"<!doctype html>
<html{{lang_attr}}{{theme_attr}}>
<head><meta charset="utf-8"><title>{{title}}</title>{{styles}}{{scripts}}{{meta}}</head>
<body data-site-template="custom">{{bar}}{{toc}}{{foot}}{{body}}</body>
</html>"#,
    )
    .expect("can write template");
    std::fs::write(root.join("assets/orionml.css"), "/* custom-site-css */\n")
        .expect("can write css");
    std::fs::write(root.join("assets/site.css"), "/* custom-shell-css */\n")
        .expect("can write css");
    std::fs::write(root.join("assets/orionml.js"), "/* custom-site-js */\n").expect("can write js");

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "build failed: {}", stderr_of(&out));

    let html = std::fs::read_to_string(root.join("build/index.html")).expect("can read");
    assert!(html.contains(r#"data-site-template="custom""#), "{html}");
    let css = std::fs::read_to_string(root.join("build/assets/orionml.css")).expect("can read");
    assert!(css.contains("custom-site-css"), "{css}");
    assert!(
        std::fs::read_to_string(root.join("build/assets/site.css"))
            .expect("can read")
            .contains("custom-shell-css")
    );
    assert!(
        std::fs::read_to_string(root.join("build/assets/orionml.js"))
            .expect("can read")
            .contains("custom-site-js")
    );

    // Built-in mode: template and assets revert to built-in versions; none of the custom bytes enter the output
    let out = orionml(&root, &["build", "--builtin"]);
    assert!(
        out.status.success(),
        "build --builtin failed: {}",
        stderr_of(&out)
    );
    let html = std::fs::read_to_string(root.join("build/index.html")).expect("can read");
    assert!(!html.contains("data-site-template"), "{html}");
    let css = std::fs::read_to_string(root.join("build/assets/orionml.css")).expect("can read");
    assert!(!css.contains("custom-site-css"), "{css}");
    assert!(
        css.contains("--orionml-bg"),
        "built-in mode should use built-in styles: {css}"
    );
}

/// A custom template missing `{{body}}` only warns and doesn't block the build: the author may have omitted it intentionally.
#[test]
fn a_template_missing_placeholders_warns_but_builds() {
    let dir = empty_dir();
    let root = init(dir.path());
    std::fs::write(
        root.join("template.html"),
        r#"<!doctype html>
<html><head><title>{{title}}</title>{{styles}}{{scripts}}</head>
<body>{{bar}}</body></html>"#,
    )
    .expect("can write template");

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "build failed: {}", stderr_of(&out));
    let stderr = stderr_of(&out);
    assert!(stderr.contains("missing placeholders"), "{stderr}");
    assert!(stderr.contains("body"), "{stderr}");
    let html = std::fs::read_to_string(root.join("build/index.html")).expect("can read");
    assert!(
        !html.contains("Welcome to OrionML"),
        "when the {{body}} placeholder is missing, the body should not appear: {html}"
    );
}

/// `oriondocs repair` restores four default files; old files are kept at `.bak`, and a second repair keeps `.bak.1`.
#[test]
fn repair_restores_defaults_and_keeps_backups() {
    let dir = empty_dir();
    let root = init(dir.path());

    std::fs::write(root.join("template.html"), "BROKEN TEMPLATE").expect("can write");
    std::fs::write(root.join("assets/orionml.css"), "BROKEN CSS").expect("can write");

    let out = orionml(&root, &["repair"]);
    assert!(out.status.success(), "repair failed: {}", stderr_of(&out));

    let template = std::fs::read_to_string(root.join("template.html")).expect("can read");
    assert!(
        template.to_ascii_lowercase().contains("<!doctype html>"),
        "{template}"
    );
    let css = std::fs::read_to_string(root.join("assets/orionml.css")).expect("can read");
    assert!(css.contains("--orionml-bg"), "{css}");

    assert_eq!(
        std::fs::read_to_string(root.join("template.html.bak")).expect("can read"),
        "BROKEN TEMPLATE"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("assets/orionml.css.bak")).expect("can read"),
        "BROKEN CSS"
    );

    // Second repair: the previous .bak must not be lost; use .bak.1 instead
    let out = orionml(&root, &["repair"]);
    assert!(out.status.success(), "repair failed: {}", stderr_of(&out));
    assert!(root.join("template.html.bak.1").is_file());
    assert!(root.join("assets/orionml.css.bak.1").is_file());
    assert_eq!(
        std::fs::read_to_string(root.join("template.html.bak")).expect("can read"),
        "BROKEN TEMPLATE"
    );
}

/// Old projects without custom files continue using the built-in template and assets.
#[test]
fn a_project_without_custom_shell_files_still_builds() {
    let dir = empty_dir();
    let root = init(dir.path());
    for path in [
        "template.html",
        "assets/orionml.css",
        "assets/site.css",
        "assets/orionml.js",
    ] {
        std::fs::remove_file(root.join(path)).expect("can delete");
    }

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "build failed: {}", stderr_of(&out));
    let html = std::fs::read_to_string(root.join("build/index.html")).expect("can read");
    assert!(html.contains("orionml-main"), "{html}");
    assert!(
        std::fs::read_to_string(root.join("build/assets/orionml.css"))
            .expect("can read")
            .contains("--orionml-bg")
    );
}

/// `--builtin` also skips extra_css / extra_js / override; normal mode uses them as usual.
#[test]
fn builtin_mode_ignores_extra_and_override_content() {
    let dir = empty_dir();
    let root = init(dir.path());
    std::fs::write(root.join("extra.css"), ".extra-marker { color: red; }\n").expect("can write");
    std::fs::write(root.join("extra.js"), "/* extra-js-marker */\n").expect("can write");
    std::fs::create_dir(root.join("override")).expect("can create");
    std::fs::write(root.join("override/override-marker.txt"), "override").expect("can write");

    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("can read");
    let text = text
        .replace(
            "# extra_css = []",
            "extra_css = [\"extra.css\"]\nextra_js = [\"extra.js\"]",
        )
        .replace(
            "# override_dir = \"override\"",
            "override_dir = \"override\"",
        );
    std::fs::write(&config, text).expect("can modify");

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "build failed: {}", stderr_of(&out));
    let html = std::fs::read_to_string(root.join("build/index.html")).expect("can read");
    assert!(html.contains("extra-marker"), "{html}");
    assert!(html.contains("extra-js-marker"), "{html}");
    assert!(root.join("build/override-marker.txt").is_file());

    let out = orionml(&root, &["build", "--builtin"]);
    assert!(
        out.status.success(),
        "build --builtin failed: {}",
        stderr_of(&out)
    );
    let html = std::fs::read_to_string(root.join("build/index.html")).expect("can read");
    assert!(!html.contains("extra-marker"), "{html}");
    assert!(!html.contains("extra-js-marker"), "{html}");
    assert!(!root.join("build/override-marker.txt").exists());
}
