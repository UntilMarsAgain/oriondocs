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
        .expect("跑得动自己")
}

/// Create a project root (a temporary directory). It starts **empty**; each test does its own init
fn empty_dir() -> tempfile::TempDir {
    tempfile::tempdir().expect("造得出临时目录")
}

/// Create a project and return its root
fn init(dir: &Path) -> std::path::PathBuf {
    let root = dir.join("站点");
    let out = orionml(dir, &["init", "站点"]);
    assert!(out.status.success(), "init 失败：{out:?}");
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
        assert!(root.join(path).exists(), "少了 {path}");
    }
    assert!(root.join("build").is_dir(), "少了 build/");

    // `new` creates a page
    let out = orionml(&root, &["new", "指南/安装"]);
    assert!(out.status.success(), "new 失败：{}", stderr_of(&out));
    assert!(
        root.join("pages/指南/安装.orionml").is_file(),
        "那一页没建出来"
    );

    // `build` produces the site
    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "build 失败：{}", stderr_of(&out));
    assert!(root.join("build/index.html").is_file(), "首页没出");
    assert!(
        root.join("build/指南/安装/index.html").is_file(),
        "嵌套页没出"
    );
    // None of build's messages should go to stdout — that channel is reserved for artifacts
    assert_eq!(stdout_of(&out), "", "build 不该往 stdout 写东西");
    assert!(stderr_of(&out).contains("build"), "{}", stderr_of(&out));
}

/// `index` in `oriondocs.toml` decides which page is the home page: the home page can have any name and live in a subdirectory,
/// yet it still lands at `index.html` at the site root; `oriondocs new`'s back-to-home link follows it too.
#[test]
fn a_configured_index_is_the_site_home() {
    let dir = empty_dir();
    let root = init(dir.path());

    std::fs::create_dir_all(root.join("pages/指南")).expect("建得出目录");
    std::fs::rename(
        root.join("pages/index.orionml"),
        root.join("pages/指南/首页.orionml"),
    )
    .expect("移动得动");
    let config = std::fs::read_to_string(root.join("oriondocs.toml")).expect("读得动");
    std::fs::write(
        root.join("oriondocs.toml"),
        config.replace("index = \"index\"", "index = \"指南/首页\""),
    )
    .expect("写得下");

    let out = orionml(&root, &["new", "乙"]);
    assert!(out.status.success(), "new 失败：{}", stderr_of(&out));
    let new_page = std::fs::read_to_string(root.join("pages/乙.orionml")).expect("读得动");
    assert!(new_page.contains("[[指南/首页|回首页]]"), "{new_page}");

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "build 失败：{}", stderr_of(&out));
    assert!(root.join("build/index.html").is_file(), "首页没出");
    assert!(
        !root.join("build/指南/首页/index.html").exists(),
        "首页不该再出一层目录"
    );
    let home = std::fs::read_to_string(root.join("build/index.html")).expect("读得动");
    assert!(home.contains("Welcome to OrionML"), "首页内容不对：{home}");
    let other = std::fs::read_to_string(root.join("build/乙/index.html")).expect("读得动");
    assert!(other.contains(r#"href="../""#), "回首页链接不对：{other}");
}

/// `index` points to a nonexistent page: build should error during page scanning instead of silently falling back to the old `index`.
#[test]
fn a_configured_index_must_exist() {
    let dir = empty_dir();
    let root = init(dir.path());
    let config = std::fs::read_to_string(root.join("oriondocs.toml")).expect("读得动");
    std::fs::write(
        root.join("oriondocs.toml"),
        config.replace("index = \"index\"", "index = \"没有这一页\""),
    )
    .expect("写得下");

    let out = orionml(&root, &["build"]);
    assert!(!out.status.success(), "指错的首页该让 build 失败");
    let error = stderr_of(&out);
    assert!(error.contains("index"), "{error}");
    assert!(error.contains("没有这一页"), "{error}");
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
        root.join("pages/甲.orionml"),
        "# 甲\n\n看 [[乙]]，也看 [[根本没有这一页]]。\n",
    )
    .expect("写得下");
    std::fs::write(root.join("pages/乙.orionml"), "# 乙\n").expect("写得下");

    let out = orionml(&root, &["build"]);
    assert!(out.status.success());
    let html = std::fs::read_to_string(root.join("build/甲/index.html")).expect("读得动");

    assert!(
        html.contains(r#"href="../%E4%B9%99/""#),
        "站内链接没指到那一页：{html}"
    );
    assert!(
        html.contains(r#"class="orionml-wikilink orionml-wikilink--missing""#),
        "指不到的那一页该是红链：{html}"
    );
    // Report each page and target that failed, one by one
    let report = stderr_of(&out);
    assert!(report.contains("甲"), "{report}");
    assert!(report.contains("根本没有这一页"), "{report}");
}

/// Cross-site links configured in `[interwiki]` resolve without red-link reports and carry
/// the green interwiki class (not the external-link arrow class)
#[test]
fn interwiki_links_resolve_to_configured_sites() {
    let dir = empty_dir();
    let root = init(dir.path());
    let config = root.join("oriondocs.toml");
    let mut text = std::fs::read_to_string(&config).expect("读得动");
    text.push_str("\n[interwiki]\nwikipedia = \"https://en.wikipedia.org/wiki/$1\"\n");
    std::fs::write(&config, text).expect("写得下");
    std::fs::write(
        root.join("pages/甲.orionml"),
        "# 甲\n\n看 [[wikipedia:Rust]] 与 [[wikipedia:Rust|Rust language]]。\n",
    )
    .expect("写得下");

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "build 失败：{}", stderr_of(&out));
    let html = std::fs::read_to_string(root.join("build/甲/index.html")).expect("读得动");
    assert!(
        html.contains(
            r#"<a class="orionml-wikilink orionml-wikilink--interwiki" data-orionml-doc="wikipedia:Rust" href="https://en.wikipedia.org/wiki/Rust" data-orionml-interwiki="wikipedia" rel="noopener">"#
        ),
        "跨站链接属性不对：{html}"
    );
    assert!(
        html.contains(">Rust language</a>"),
        "跨站链接显示文字不对：{html}"
    );
    assert!(
        !html.contains("orionml-wikilink--missing"),
        "跨站链接不该是红链：{html}"
    );
    assert!(
        !html.contains("orionml-external"),
        "跨站链接不该带外链箭头类：{html}"
    );
    let css = std::fs::read_to_string(root.join("build/assets/site.css")).expect("读得动");
    assert!(
        css.contains("orionml-wikilink--interwiki") && css.contains("--orionml-interwiki"),
        "缺少跨站链接绿色样式"
    );
}

/// The `.nojekyll` in the output is required: without it GitHub Pages runs Jekyll, and Jekyll **silently drops**
/// directories starting with `_` — pages under `pages/_drafts/` are generated but 404 after pushing, **with no error**.
#[test]
fn the_build_stops_github_pages_from_running_jekyll() {
    let dir = empty_dir();
    let root = init(dir.path());
    let draft = root.join("pages/_草稿");
    std::fs::create_dir_all(&draft).expect("建得出");
    std::fs::write(draft.join("某页.orionml"), "# 草稿\n").expect("写得下");

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "{}", stderr_of(&out));
    assert!(
        root.join("build/.nojekyll").exists(),
        "少了 .nojekyll：带 _ 的目录推上去会被丢掉"
    );
    // And that page is indeed output (`.nojekyll` tells the server not to drop it, not orionml not to output it)
    assert!(root.join("build/_草稿/某页/index.html").exists());
}

/// A canonical is only emitted when `site_url` is configured, while **in-page links remain relative**
#[test]
fn site_url_gives_a_canonical_and_leaves_the_links_alone() {
    let dir = empty_dir();
    let root = init(dir.path());
    std::fs::write(
        root.join("pages/甲.orionml"),
        "# 甲\n\n一句话说明\n\n看 [[乙]]。\n",
    )
    .expect("写得下");
    std::fs::write(root.join("pages/乙.orionml"), "# 乙\n").expect("写得下");

    // Without `base_url` configured: no canonical
    assert!(orionml(&root, &["build"]).status.success());
    let plain = std::fs::read_to_string(root.join("build/甲/index.html")).expect("读得动");
    assert!(!plain.contains("rel=\"canonical"), "{plain}");

    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("读得动");
    std::fs::write(
        &config,
        text.replace(
            "site_description = \"\"",
            "site_description = \"一句话说明\"",
        )
        .replace(
            "site_name =",
            "base_url = \"https://x.github.io/repo\"\nsite_name =",
        ),
    )
    .expect("改得下");
    assert!(orionml(&root, &["build"]).status.success());

    let html = std::fs::read_to_string(root.join("build/甲/index.html")).expect("读得动");
    assert!(
        html.contains(r#"<link rel="canonical" href="https://x.github.io/repo/甲/">"#),
        "{html}"
    );
    assert!(
        html.contains(r#"<meta name="description" content="一句话说明">"#),
        "{html}"
    );
    // In-page links remain relative — that is what lets the whole site live under a subpath
    assert!(
        html.contains(r#"href="../%E4%B9%99/""#),
        "canonical 不该把相对链接也变成绝对的：{html}"
    );

    // The home page's canonical is the site root itself
    let home = std::fs::read_to_string(root.join("build/index.html")).expect("读得动");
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
        ("乙", "# 乙\n\n回 [[index]]。\n"),
        ("指南/入门", "# 入门\n\n看 [[手册]]，看 [[乙]]。\n"),
        ("指南/深入/安装", "# 安装\n\n回 [[入门]]。\n"),
        ("手册", "# 手册\n\n看 [[指南/深入/安装]]。\n"),
    ] {
        let path = root.join(format!("pages/{at}.orionml"));
        std::fs::create_dir_all(path.parent().expect("有上一层")).expect("建得出");
        std::fs::write(&path, body).expect("写得下");
    }

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "{}", stderr_of(&out));

    // Treat each output page as if opened at its own address and resolve every link inside it
    for page in ["index", "乙", "指南/入门", "指南/深入/安装", "手册"] {
        // The home page lands at the site root (`build/index.html`), not in the `build/index/` directory
        let at = if page == "index" {
            "build/index.html".to_string()
        } else {
            format!("build/{page}/index.html")
        };
        let html = std::fs::read_to_string(root.join(&at)).expect("读得动");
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
                "{address} 里的 {target} 落到了 {landed}，那儿没有页面"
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
    std::fs::write(root.join("pages/甲.orionml"), "# 甲\n\n[[还没写]]\n").expect("写得下");

    assert!(orionml(&root, &["build"]).status.success(), "默认不该失败");

    let out = orionml(&root, &["build", "--strict"]);
    assert!(!out.status.success(), "--strict 下红链该让 build 失败");
    assert!(stderr_of(&out).contains("红链"), "{}", stderr_of(&out));
}

/// Running build in a directory that is not a project should say "this is not a project" and point to init
#[test]
fn build_outside_a_project_says_so_and_points_at_init() {
    let dir = empty_dir();
    let out = orionml(dir.path(), &["build"]);

    assert!(!out.status.success());
    let message = stderr_of(&out);
    assert!(message.contains("不是一个 oriondocs 项目"), "{message}");
    assert!(message.contains("oriondocs init"), "{message}");
}

/// Page names may not escape upward: `../escape` must be **rejected immediately** with a clear page-name error —
/// rather than creating a file outside `pages/` (that is no longer "creating a page")
#[test]
fn new_refuses_to_climb_out_of_pages() {
    let dir = empty_dir();
    let root = init(dir.path());

    let out = orionml(&root, &["new", "../逃出"]);
    assert!(!out.status.success(), "页名不许跑出 pages/");
    assert!(stderr_of(&out).contains("页名"), "{}", stderr_of(&out));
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

    assert_eq!(out.status.code(), Some(2), "用法错是退出码 2");
    assert!(stderr_of(&out).contains("buidl"), "{}", stderr_of(&out));
}

/// `serve` should also say so in a non-project directory — like build, it looks for the project first
#[test]
fn serve_outside_a_project_says_so() {
    let dir = empty_dir();
    let out = orionml(dir.path(), &["serve"]);

    assert!(!out.status.success());
    assert!(
        stderr_of(&out).contains("不是一个 oriondocs 项目"),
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
    let text = std::fs::read_to_string(&config).expect("读得动");
    std::fs::write(&config, format!("{text}\noverride_dir = \"override\"\n")).expect("改得下");

    std::fs::create_dir_all(root.join("override")).expect("建得出");
    std::fs::write(
        root.join("override/CNAME"),
        "example.com
",
    )
    .expect("写得下");
    std::fs::write(
        root.join("override/robots.txt"),
        "User-agent: *
Disallow: /private/
",
    )
    .expect("写得下");
    std::fs::write(
        root.join("override/index.html"),
        "<h1>自定义首页</h1>
",
    )
    .expect("写得下");

    assert!(orionml(&root, &["build"]).status.success());
    assert_eq!(
        std::fs::read_to_string(root.join("build/CNAME"))
            .expect("读得动")
            .trim(),
        "example.com"
    );
    assert!(
        std::fs::read_to_string(root.join("build/robots.txt"))
            .expect("读得动")
            .contains("Disallow: /private/")
    );
    assert_eq!(
        std::fs::read_to_string(root.join("build/index.html"))
            .expect("读得动")
            .trim(),
        "<h1>自定义首页</h1>"
    );

    // A different configured name works too
    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("读得动");
    std::fs::write(
        &config,
        text.replace(
            "override_dir = \"override\"",
            "override_dir = \"我的覆盖层\"",
        ),
    )
    .expect("改得下");
    std::fs::create_dir_all(root.join("我的覆盖层")).expect("建得出");
    std::fs::write(
        root.join("我的覆盖层/test.txt"),
        "custom-override
",
    )
    .expect("写得下");

    assert!(orionml(&root, &["build"]).status.success());
    assert_eq!(
        std::fs::read_to_string(root.join("build/test.txt"))
            .expect("读得动")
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
    let text = std::fs::read_to_string(&config).expect("读得动");
    std::fs::write(&config, format!("{text}\noverride_dir = \"override\"\n")).expect("改得下");

    std::fs::create_dir_all(root.join("override")).expect("建得出");
    std::fs::write(dir.path().join("secret.txt"), "不该进产物").expect("写得下");
    std::os::unix::fs::symlink(
        dir.path().join("secret.txt"),
        root.join("override/leak.txt"),
    )
    .expect("建得出符号链接");

    assert!(orionml(&root, &["build"]).status.success());
    assert!(
        !root.join("build/leak.txt").exists(),
        "覆盖层里的符号链接不该被拷进产物"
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
    std::fs::create_dir_all(root.join("assets")).expect("建得出");
    std::fs::write(root.join("assets/icon.png"), PNG).expect("写得下");

    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("读得动");
    std::fs::write(
        &config,
        text.replace(
            "favicon = \"assets/logo.svg\"",
            "favicon = \"assets/icon.png\"",
        ),
    )
    .expect("改得下");

    // Previously this failed with "stream did not contain valid UTF-8"
    let out = orionml(&root, &["build"]);
    assert!(
        out.status.success(),
        "二进制 favicon 该能 build：{}",
        stderr_of(&out)
    );

    // The file is copied into `assets/` **byte for byte**
    let copied = std::fs::read(root.join("build/assets/icon.png")).expect("读得动");
    assert_eq!(copied, PNG, "拷出来的字节该与源文件一致");

    // Every page carries that `<link>`, with the address counted correctly for its depth
    let home = std::fs::read_to_string(root.join("build/index.html")).expect("读得动");
    assert!(
        home.contains(r#"<link rel="icon" href="assets/icon.png">"#),
        "{home}"
    );

    // Deep page: the address must go up enough levels (one short and the icon 404s while the page still builds with no error)
    assert!(orionml(&root, &["new", "指南/安装"]).status.success());
    assert!(orionml(&root, &["build"]).status.success());
    let deep = std::fs::read_to_string(root.join("build/指南/安装/index.html")).expect("读得动");
    assert!(
        deep.contains(r#"<link rel="icon" href="../../assets/icon.png">"#),
        "深层页的图标地址要数对层数：{deep}"
    );
}

/// Without `favicon` there is no `<link>` — the browser draws its own, not an empty icon
#[test]
fn without_a_favicon_there_is_no_icon_link() {
    let dir = empty_dir();
    let root = init(dir.path());
    // The skeleton configures favicon — remove it to verify "not shown when not provided"
    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("读得动");
    std::fs::write(&config, text.replace("favicon = \"assets/logo.svg\"\n", "")).expect("改得下");
    assert!(orionml(&root, &["build"]).status.success());
    let home = std::fs::read_to_string(root.join("build/index.html")).expect("读得动");
    assert!(!home.contains("rel=\"icon\""), "{home}");
}

/// A configured favicon that cannot be read is an **error** — it's a typo, and an unreadable tiny icon would just silently make
/// the browser draw a default.
#[test]
fn a_favicon_that_cannot_be_read_is_refused() {
    let dir = empty_dir();
    let root = init(dir.path());
    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("读得动");
    std::fs::write(
        &config,
        text.replace(
            "favicon = \"assets/logo.svg\"",
            "favicon = \"assets/没有这个.png\"",
        ),
    )
    .expect("改得下");

    let out = orionml(&root, &["build"]);
    assert!(!out.status.success(), "读不到的 favicon 该报错");
    let message = stderr_of(&out);
    assert!(message.contains("favicon"), "{message}");
}

/// A favicon filename that collides with a built-in site asset must be **refused**, not silently override `orionml.css` / `orionml.js`
#[test]
fn a_favicon_may_not_take_over_a_built_in_asset() {
    let dir = empty_dir();
    let root = init(dir.path());
    std::fs::create_dir(root.join("other")).expect("建得出");
    std::fs::write(root.join("other/orionml.js"), "body { color: red; }").expect("写得下");

    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("读得动");
    std::fs::write(
        &config,
        text.replace(
            "favicon = \"assets/logo.svg\"",
            "favicon = \"other/orionml.js\"",
        ),
    )
    .expect("改得下");

    let out = orionml(&root, &["build"]);
    assert!(!out.status.success(), "同名资源该被拒绝");
    let message = stderr_of(&out);
    assert!(message.contains("拒绝覆盖"), "{message}");
    assert!(message.contains("orionml.js"), "{message}");
}

/// A favicon and logo pointing to the same file is reasonable: the second copy has identical content, so it should not report a duplicate name
#[test]
fn a_favicon_and_logo_may_share_one_file() {
    let dir = empty_dir();
    let root = init(dir.path());
    std::fs::create_dir_all(root.join("assets")).expect("建得出");
    std::fs::write(root.join("assets/icon.svg"), "<svg/>").expect("写得下");

    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("读得动");
    let text = text
        .replace(
            "favicon = \"assets/logo.svg\"",
            "favicon = \"assets/icon.svg\"",
        )
        .replace("logo = \"assets/logo.svg\"", "logo = \"assets/icon.svg\"");
    std::fs::write(&config, text).expect("改得下");

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "{}", stderr_of(&out));
    let home = std::fs::read_to_string(root.join("build/index.html")).expect("读得动");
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

    std::fs::create_dir_all(root.join("assets")).expect("建得出");
    std::fs::write(root.join("assets/logo.svg"), "<svg/>").expect("写得下");

    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("读得动");
    // The skeleton configures both favicon and logo; this test keeps only the logo
    std::fs::write(&config, text.replace("favicon = \"assets/logo.svg\"\n", "")).expect("改得下");

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "{}", stderr_of(&out));
    assert!(
        root.join("build/assets/logo.svg").is_file(),
        "logo 该被拷进 assets"
    );

    let home = std::fs::read_to_string(root.join("build/index.html")).expect("读得动");
    // logo and favicon are two things: with only logo configured, the icon is in the top bar and the tab has no link
    assert!(
        home.contains(r#"<img class="orionml-bar__logo" src="assets/logo.svg" alt="">"#),
        "顶栏该有那个图标：{home}"
    );
    assert!(
        !home.contains("rel=\"icon\""),
        "没配 favicon 就不该有那个 link：{home}"
    );

    // On deep pages the address must count the levels correctly
    assert!(orionml(&root, &["new", "指南/安装"]).status.success());
    assert!(orionml(&root, &["build"]).status.success());
    let deep = std::fs::read_to_string(root.join("build/指南/安装/index.html")).expect("读得动");
    assert!(
        deep.contains(r#"<img class="orionml-bar__logo" src="../../assets/logo.svg" alt="">"#),
        "深层页的图标地址要数对层数：{deep}"
    );
}

/// `logo` and `favicon` pointing to the same image — a common setup; both must be present and independent
#[test]
fn logo_and_favicon_can_point_at_the_same_file() {
    let dir = empty_dir();
    let root = init(dir.path());

    std::fs::create_dir_all(root.join("assets")).expect("建得出");
    std::fs::write(root.join("assets/icon.svg"), "<svg/>").expect("写得下");

    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("读得动");
    std::fs::write(
        &config,
        text.replace(
            "favicon = \"assets/logo.svg\"",
            "favicon = \"assets/icon.svg\"",
        )
        .replace("logo = \"assets/logo.svg\"", "logo = \"assets/icon.svg\""),
    )
    .expect("改得下");

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "{}", stderr_of(&out));
    let home = std::fs::read_to_string(root.join("build/index.html")).expect("读得动");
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
    let text = std::fs::read_to_string(&config).expect("读得动");
    std::fs::write(&config, text.replace("logo = \"assets/logo.svg\"\n", "")).expect("改得下");
    assert!(orionml(&root, &["build"]).status.success());
    let home = std::fs::read_to_string(root.join("build/index.html")).expect("读得动");
    assert!(
        !home.contains("orionml-bar__logo"),
        "不该凭空有那个图标：{home}"
    );
    assert!(home.contains("orionml-bar__title"), "站点名照旧：{home}");
}

/// `-C, --dir`: **can work from outside the project** — finding the project, creating pages, and producing output all start from it,
/// not from the directory where the process currently sits
#[test]
fn the_workdir_flag_lets_you_work_from_outside_the_project() {
    let dir = empty_dir();
    let root = init(dir.path());
    // The process deliberately stays outside the project: without `-C`, not even `oriondocs.toml` would be found here
    let elsewhere = dir.path().join("别处");
    std::fs::create_dir(&elsewhere).expect("造得出别处");
    let at = root.display().to_string();

    let out = orionml(&elsewhere, &["-C", &at, "new", "甲"]);
    assert!(out.status.success(), "new 失败：{}", stderr_of(&out));
    assert!(
        root.join("pages/甲.orionml").is_file(),
        "那一页该落在项目里"
    );
    assert!(!elsewhere.join("pages").exists(), "不该落到进程当前目录下");

    let out = orionml(&elsewhere, &["-C", &at, "build"]);
    assert!(out.status.success(), "build 失败：{}", stderr_of(&out));
    assert!(root.join("build/index.html").is_file(), "产物该落在项目里");
    assert!(!elsewhere.join("build").exists(), "产物不该长在别处");
}

/// If the directory can't be entered, say **immediately** which directory — don't let every later path report "cannot find oriondocs.toml"
#[test]
fn the_workdir_flag_says_so_when_the_directory_is_not_there() {
    let dir = empty_dir();
    let out = orionml(dir.path(), &["-C", "压根没有的目录", "build"]);
    assert!(!out.status.success(), "进不去就该失败");
    let message = stderr_of(&out);
    assert!(message.contains("压根没有的目录"), "{message}");
    assert!(
        !message.contains("oriondocs.toml"),
        "还没走到找项目那一步：{message}"
    );
}

/// `-C` and the `[dir]` after `init` are **two different things**: one says where you stand, the other where to create,
/// and the latter is resolved relative to the former — `oriondocs -C somewhere init subsite` is `somewhere/subsite`
#[test]
fn init_builds_into_the_workdir_rather_than_the_process_dir() {
    let dir = empty_dir();
    let base = dir.path().join("某处");
    std::fs::create_dir(&base).expect("造得出某处");
    let elsewhere = dir.path().join("别处");
    std::fs::create_dir(&elsewhere).expect("造得出别处");

    let at = base.display().to_string();
    let out = orionml(&elsewhere, &["-C", &at, "init", "子站"]);
    assert!(out.status.success(), "init 失败：{}", stderr_of(&out));
    assert!(
        base.join("子站/oriondocs.toml").is_file(),
        "该建在 -C 那个目录里"
    );
    assert!(!elsewhere.join("子站").exists(), "不该长在进程当前目录下");
}

/// `--jobs` is only parallelism and must not change the output: the same project built with 1 and 4 threads is byte-for-byte identical
#[test]
fn jobs_do_not_change_the_output() {
    use std::collections::BTreeMap;

    fn snapshot(dir: &Path) -> BTreeMap<String, Vec<u8>> {
        let mut out = BTreeMap::new();
        let mut queue = vec![dir.to_path_buf()];
        while let Some(path) = queue.pop() {
            for entry in std::fs::read_dir(&path).expect("读得动目录") {
                let entry = entry.expect("读得动条目");
                let path = entry.path();
                if path.is_dir() {
                    queue.push(path);
                } else {
                    let key = path
                        .strip_prefix(dir)
                        .expect("在产物里")
                        .to_string_lossy()
                        .into_owned();
                    let bytes = std::fs::read(&path).expect("读得动文件");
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
            root.join(format!("pages/页{index}.orionml")),
            format!("# 页 {index}\n\n::note:\n  第 {index} 页的正文。\n\n::css:\n  .p{index} {{ color: red; }}\n"),
        )
        .expect("写得下");
    }

    assert!(orionml(&root, &["build", "--jobs", "1"]).status.success());
    let one = snapshot(&root.join("build"));
    assert!(orionml(&root, &["build", "--jobs", "4"]).status.success());
    let four = snapshot(&root.join("build"));
    assert_eq!(one, four, "并行与单线程的产物该完全一致");
}

/// `--clean` must not delete outside the project: `build_dir = "../victim"` must error before deleting anything
#[test]
fn clean_refuses_a_build_dir_outside_the_project() {
    let dir = empty_dir();
    let root = init(dir.path());
    let victim = dir.path().join("victim");
    std::fs::create_dir_all(&victim).expect("建得出");
    std::fs::write(victim.join("keep.txt"), "重要文件").expect("写得下");

    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("读得动");
    std::fs::write(
        &config,
        text.replace("build_dir = \"build\"", "build_dir = \"../victim\""),
    )
    .expect("改得下");

    let out = orionml(&root, &["build", "--clean"]);
    assert!(!out.status.success(), "该拒绝：{out:?}");
    let stderr = stderr_of(&out);
    assert!(
        stderr.contains("site_dir") || stderr.contains("项目"),
        "{stderr}"
    );
    assert!(
        victim.join("keep.txt").is_file(),
        "项目外的目录不该被清：{}",
        victim.display()
    );
}

/// On build failure the old site must not be replaced: output to a temp directory first, rename only after everything succeeds.
#[test]
fn a_failed_build_leaves_the_previous_site_untouched() {
    let dir = empty_dir();
    let root = init(dir.path());
    assert!(orionml(&root, &["build"]).status.success());

    let before = std::fs::read_to_string(root.join("build/index.html")).expect("读得动");
    // Not valid UTF-8: reading this page fails the entire build
    std::fs::write(root.join("pages/坏页.orionml"), [0xff, 0xfe, 0xfd]).expect("写得下");

    let out = orionml(&root, &["build"]);
    assert!(!out.status.success(), "该失败：{out:?}");

    let after = std::fs::read_to_string(root.join("build/index.html")).expect("读得动");
    assert_eq!(before, after, "失败的构建不该动旧站点");
    assert!(!root.join("build/坏页/index.html").exists());
    let stray: Vec<String> = std::fs::read_dir(&root)
        .expect("读得动项目根")
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(".build.orionml-"))
        .collect();
    assert!(stray.is_empty(), "临时/备份目录不该留在项目里：{stray:?}");
}

/// `build` is a **full directory replacement**: files left from last time that aren't generated this time must not remain in output
#[test]
fn a_rebuild_replaces_the_whole_site_dir() {
    let dir = empty_dir();
    let root = init(dir.path());
    assert!(orionml(&root, &["build"]).status.success());

    std::fs::write(root.join("build/旧文件.txt"), "上一版").expect("写得下");
    assert!(orionml(&root, &["build"]).status.success());
    assert!(
        !root.join("build/旧文件.txt").exists(),
        "不在这一版产物里的文件应当消失"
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
        "# 首页\n\n::css:\n  .custom { color: red; }\n\n::css:\n  .custom { color: red; }\n\n::js:\n  console.log(1);\n",
    )
    .expect("写得下");

    // A nested page references the same ::css
    std::fs::create_dir_all(root.join("pages/指南")).expect("造得出目录");
    std::fs::write(
        root.join("pages/指南/页.orionml"),
        "# 另一页\n\n::css:\n  .custom { color: red; }\n",
    )
    .expect("写得下");

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "build 失败：{}", stderr_of(&out));

    // Only one js asset file remains (`orionml.js` is the default script and doesn't count)
    let mut extracted: Vec<String> = std::fs::read_dir(root.join("build/assets"))
        .expect("有 assets 目录")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("orionml-") && name != "orionml.js")
        .collect();
    extracted.sort();
    assert_eq!(extracted.len(), 1, "该只有一份 js：{extracted:?}");

    // The home page's ::css goes into <style> in head; duplicate content appears only once
    let index = std::fs::read_to_string(root.join("build/index.html")).expect("读得动");
    assert!(!index.contains("href=\"assets/orionml-"), "{index}");
    assert!(index.contains("src=\"assets/orionml-"), "{index}");
    assert_eq!(
        index.matches(".custom { color: red; }").count(),
        1,
        "重复的 ::css 只该出现一次：{index}"
    );

    // Nested page also puts its styles in its own head
    let nested = std::fs::read_to_string(root.join("build/指南/页/index.html")).expect("读得动");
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
        "# 首页\n\n::tabs default=1:\n  [北岸]\n    ::css:\n      .north-only { color: red; }\n    ::js:\n      console.log(\"north\");\n  [南岸]\n    ::css:\n      .south-only { color: blue; }\n",
    )
    .expect("写得下");

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "build 失败：{}", stderr_of(&out));

    let html = std::fs::read_to_string(root.join("build/index.html")).expect("读得动");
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
        .expect("读得动")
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
    assert_eq!(css, 2, "两份面板 CSS 都该落盘");
    assert_eq!(js, 1, "面板脚本该落盘");
}

/// Title comes from the heading structure in the render report: indented `#` counts too, no longer relying on column-start scanning
#[test]
fn an_indented_heading_becomes_the_page_title() {
    let dir = empty_dir();
    let root = init(dir.path());
    std::fs::write(root.join("pages/甲.orionml"), "   # 缩进标题\n\n正文\n").expect("写得下");
    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "build 失败：{}", stderr_of(&out));
    let html = std::fs::read_to_string(root.join("build/甲/index.html")).expect("读得动");
    assert!(html.contains("<title>缩进标题"), "{html}");
    assert!(html.contains("<h1"), "{html}");
}

/// Block problems in the report come from the render site, not by counting class names in HTML — `template--problem`
/// written in code/body text must not be counted as a problem
#[test]
fn code_that_looks_like_a_problem_box_is_not_counted() {
    let dir = empty_dir();
    let root = init(dir.path());
    std::fs::write(
        root.join("pages/甲.orionml"),
        "正文里写着 template--problem。\n\n```html\n<div class=\"orionml-template--unknown\">x</div>\n```\n",
    )
    .expect("写得下");
    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "build 失败：{}", stderr_of(&out));
    let report = stderr_of(&out);
    assert!(!report.contains("块有问题"), "{report}");
    assert!(report.contains("没有红链，也没有块问题"), "{report}");
}

/// The `pages_dir` in config is itself a symlink pointing outside the project: refuse before reading any page
#[test]
fn a_symlinked_pages_dir_is_refused() {
    let dir = empty_dir();
    let root = init(dir.path());
    std::fs::rename(root.join("pages"), root.join("real-pages")).expect("挪得动");
    std::os::unix::fs::symlink(root.join("real-pages"), root.join("pages"))
        .expect("建得出符号链接");

    let out = orionml(&root, &["build"]);
    assert!(!out.status.success(), "该拒绝：{out:?}");
    let message = stderr_of(&out);
    assert!(message.contains("pages_dir"), "{message}");
    assert!(message.contains("符号链接"), "{message}");
    assert!(!root.join("build/index.html").is_file(), "不该出站点");
}

/// Absolute paths likewise cannot lead the build outside the project
#[test]
fn an_absolute_config_path_is_refused() {
    let dir = empty_dir();
    let root = init(dir.path());
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(&outside).expect("建得出");
    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("读得动");
    std::fs::write(
        &config,
        text.replace(
            "build_dir = \"build\"",
            &format!("build_dir = \"{}\"", outside.display()),
        ),
    )
    .expect("改得下");

    let out = orionml(&root, &["build"]);
    assert!(!out.status.success(), "该拒绝：{out:?}");
    let message = stderr_of(&out);
    assert!(message.contains("build_dir"), "{message}");
    assert!(message.contains("绝对路径"), "{message}");
    assert!(!outside.join("index.html").exists(), "不该写到项目外");
}

/// `oriondocs new` page names may include subdirectories, but if that level is a symlink, files must not be written outside the project
#[test]
fn new_refuses_a_symlinked_subdirectory() {
    let dir = empty_dir();
    let root = init(dir.path());
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(&outside).expect("建得出");
    std::os::unix::fs::symlink(&outside, root.join("pages/链接")).expect("建得出符号链接");

    let out = orionml(&root, &["new", "链接/新页"]);
    assert!(!out.status.success(), "该拒绝：{out:?}");
    let message = stderr_of(&out);
    assert!(message.contains("符号链接"), "{message}");
    assert!(!outside.join("新页.orionml").exists(), "不该写到项目外");
}

/// Extra CSS in config is also within the run-directory boundary — never read anything outside the project
#[test]
fn extra_css_outside_the_project_is_refused() {
    let dir = empty_dir();
    let root = init(dir.path());
    let outside = dir.path().join("外面.css");
    std::fs::write(&outside, "body { color: red }").expect("写得下");
    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("读得动");
    std::fs::write(&config, format!("{text}\nextra_css = [\"../外面.css\"]\n")).expect("改得下");

    let out = orionml(&root, &["build"]);
    assert!(!out.status.success(), "该拒绝：{out:?}");
    let message = stderr_of(&out);
    assert!(message.contains("extra_css[0]"), "{message}");
    assert!(message.contains(".."), "{message}");
}

/// Even `oriondocs.toml` itself cannot be a symlink leading outside the project
#[test]
fn a_symlinked_config_file_is_refused() {
    let dir = empty_dir();
    let root = init(dir.path());
    let outside = dir.path().join("外面.toml");
    std::fs::rename(root.join("oriondocs.toml"), &outside).expect("挪得动");
    std::os::unix::fs::symlink(&outside, root.join("oriondocs.toml")).expect("建得出符号链接");

    let out = orionml(&root, &["build"]);
    assert!(!out.status.success(), "该拒绝：{out:?}");
    let message = stderr_of(&out);
    assert!(message.contains("符号链接"), "{message}");
}

/// Change footer in `oriondocs.toml`, keeping all other content as-is
fn set_footer(root: &Path, footer: &str) {
    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("读得动");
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
    std::fs::write(config, changed).expect("改得下");
}

/// footer allows inline Markdown; the rendered result must not be wrapped in another `<p>`
#[test]
fn footer_markdown_is_rendered_inline() {
    let dir = empty_dir();
    let root = init(dir.path());
    set_footer(&root, "底栏 **粗体**");

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "build 失败：{}", stderr_of(&out));
    let html = std::fs::read_to_string(root.join("build/index.html")).expect("读得动");
    assert!(
        html.contains("orionml-foot__text\">底栏 <strong>粗体</strong></span>"),
        "footer 没有行内渲染：{html}"
    );
    assert!(
        !html.contains("orionml-foot__text\"><p>"),
        "footer 里不该再套段落：{html}"
    );
}

/// Key constraint for footer: accepts only inline results; block content must be refused
#[test]
fn a_block_footer_is_refused() {
    let dir = empty_dir();
    let root = init(dir.path());
    set_footer(&root, "底栏\n::element tag=div:\n  块");

    let out = orionml(&root, &["build"]);
    assert!(!out.status.success(), "该拒绝：{out:?}");
    let message = stderr_of(&out);
    assert!(message.contains("footer 只支持行内内容"), "{message}");
}

/// Internal links in footer also use the project resolver, with addresses computed for the current page's depth
#[test]
fn footer_internal_links_use_the_page_resolver() {
    let dir = empty_dir();
    let root = init(dir.path());
    let new = orionml(&root, &["new", "指南/安装"]);
    assert!(new.status.success(), "new 失败：{}", stderr_of(&new));
    set_footer(&root, "去 [[index]]");

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "build 失败：{}", stderr_of(&out));
    let home = std::fs::read_to_string(root.join("build/index.html")).expect("读得动");
    assert!(
        home.contains(
            "orionml-foot__text\">去 <a class=\"orionml-wikilink\" data-orionml-doc=\"index\" href=\"./\""
        ),
        "首页 footer 链接不对：{home}"
    );
    let nested = std::fs::read_to_string(root.join("build/指南/安装/index.html")).expect("读得动");
    assert!(
        nested.contains("orionml-foot__text\">去 <a class=\"orionml-wikilink\" data-orionml-doc=\"index\" href=\"../../\""),
        "嵌套页 footer 链接不对：{nested}"
    );
    assert!(!home.contains("orionml-wikilink--missing"), "{home}");
}

/// Unrecognized internal links in footer also go into the build report
#[test]
fn a_missing_footer_link_is_reported() {
    let dir = empty_dir();
    let root = init(dir.path());
    set_footer(&root, "去 [[不存在的页面]]");

    let out = orionml(&root, &["build"]);
    assert!(
        out.status.success(),
        "普通 build 不该因红链失败：{}",
        stderr_of(&out)
    );
    let message = stderr_of(&out);
    assert!(message.contains("红链 1 条"), "{message}");
    assert!(message.contains("footer → [[不存在的页面]]"), "{message}");
}

/// Footer resolution must include project templates: inline templates may also come from templates/
#[test]
fn footer_can_use_a_project_template() {
    let dir = empty_dir();
    let root = init(dir.path());
    std::fs::write(
        root.join("templates/mark.orionml"),
        "::element tag=span class=orionml-foot-mark inline=on:\n  来自模板\n",
    )
    .expect("写模板");
    set_footer(&root, "::mark:");

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "build 失败：{}", stderr_of(&out));
    let home = std::fs::read_to_string(root.join("build/index.html")).expect("读得动");
    assert!(home.contains("orionml-foot-mark"), "{home}");
    assert!(home.contains("来自模板"), "{home}");
    let footer = home.split_once("orionml-foot__text").expect("有 footer").1;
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
    .expect("写得下 template");
    std::fs::write(root.join("assets/orionml.css"), "/* custom-site-css */\n").expect("写得下 css");
    std::fs::write(root.join("assets/site.css"), "/* custom-shell-css */\n").expect("写得下 css");
    std::fs::write(root.join("assets/orionml.js"), "/* custom-site-js */\n").expect("写得下 js");

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "build 失败：{}", stderr_of(&out));

    let html = std::fs::read_to_string(root.join("build/index.html")).expect("读得动");
    assert!(html.contains(r#"data-site-template="custom""#), "{html}");
    let css = std::fs::read_to_string(root.join("build/assets/orionml.css")).expect("读得动");
    assert!(css.contains("custom-site-css"), "{css}");
    assert!(
        std::fs::read_to_string(root.join("build/assets/site.css"))
            .expect("读得动")
            .contains("custom-shell-css")
    );
    assert!(
        std::fs::read_to_string(root.join("build/assets/orionml.js"))
            .expect("读得动")
            .contains("custom-site-js")
    );

    // Built-in mode: template and assets revert to built-in versions; none of the custom bytes enter the output
    let out = orionml(&root, &["build", "--builtin"]);
    assert!(
        out.status.success(),
        "build --builtin 失败：{}",
        stderr_of(&out)
    );
    let html = std::fs::read_to_string(root.join("build/index.html")).expect("读得动");
    assert!(!html.contains("data-site-template"), "{html}");
    let css = std::fs::read_to_string(root.join("build/assets/orionml.css")).expect("读得动");
    assert!(!css.contains("custom-site-css"), "{css}");
    assert!(css.contains("--orionml-bg"), "内建模式该用内建样式：{css}");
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
    .expect("写得下 template");

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "build 失败：{}", stderr_of(&out));
    let stderr = stderr_of(&out);
    assert!(stderr.contains("缺少占位符"), "{stderr}");
    assert!(stderr.contains("body"), "{stderr}");
    let html = std::fs::read_to_string(root.join("build/index.html")).expect("读得动");
    assert!(
        !html.contains("Welcome to OrionML"),
        "缺少 {{body}} 占位符时正文不应出现：{html}"
    );
}

/// `oriondocs repair` restores four default files; old files are kept at `.bak`, and a second repair keeps `.bak.1`.
#[test]
fn repair_restores_defaults_and_keeps_backups() {
    let dir = empty_dir();
    let root = init(dir.path());

    std::fs::write(root.join("template.html"), "BROKEN TEMPLATE").expect("写得下");
    std::fs::write(root.join("assets/orionml.css"), "BROKEN CSS").expect("写得下");

    let out = orionml(&root, &["repair"]);
    assert!(out.status.success(), "repair 失败：{}", stderr_of(&out));

    let template = std::fs::read_to_string(root.join("template.html")).expect("读得动");
    assert!(
        template.to_ascii_lowercase().contains("<!doctype html>"),
        "{template}"
    );
    let css = std::fs::read_to_string(root.join("assets/orionml.css")).expect("读得动");
    assert!(css.contains("--orionml-bg"), "{css}");

    assert_eq!(
        std::fs::read_to_string(root.join("template.html.bak")).expect("读得动"),
        "BROKEN TEMPLATE"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("assets/orionml.css.bak")).expect("读得动"),
        "BROKEN CSS"
    );

    // Second repair: the previous .bak must not be lost; use .bak.1 instead
    let out = orionml(&root, &["repair"]);
    assert!(out.status.success(), "repair 失败：{}", stderr_of(&out));
    assert!(root.join("template.html.bak.1").is_file());
    assert!(root.join("assets/orionml.css.bak.1").is_file());
    assert_eq!(
        std::fs::read_to_string(root.join("template.html.bak")).expect("读得动"),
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
        std::fs::remove_file(root.join(path)).expect("删得掉");
    }

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "build 失败：{}", stderr_of(&out));
    let html = std::fs::read_to_string(root.join("build/index.html")).expect("读得动");
    assert!(html.contains("orionml-main"), "{html}");
    assert!(
        std::fs::read_to_string(root.join("build/assets/orionml.css"))
            .expect("读得动")
            .contains("--orionml-bg")
    );
}

/// `--builtin` also skips extra_css / extra_js / override; normal mode uses them as usual.
#[test]
fn builtin_mode_ignores_extra_and_override_content() {
    let dir = empty_dir();
    let root = init(dir.path());
    std::fs::write(root.join("extra.css"), ".extra-marker { color: red; }\n").expect("写得下");
    std::fs::write(root.join("extra.js"), "/* extra-js-marker */\n").expect("写得下");
    std::fs::create_dir(root.join("override")).expect("建得出");
    std::fs::write(root.join("override/override-marker.txt"), "override").expect("写得下");

    let config = root.join("oriondocs.toml");
    let text = std::fs::read_to_string(&config).expect("读得动");
    let text = text
        .replace(
            "# extra_css = []",
            "extra_css = [\"extra.css\"]\nextra_js = [\"extra.js\"]",
        )
        .replace(
            "# override_dir = \"override\"",
            "override_dir = \"override\"",
        );
    std::fs::write(&config, text).expect("改得下");

    let out = orionml(&root, &["build"]);
    assert!(out.status.success(), "build 失败：{}", stderr_of(&out));
    let html = std::fs::read_to_string(root.join("build/index.html")).expect("读得动");
    assert!(html.contains("extra-marker"), "{html}");
    assert!(html.contains("extra-js-marker"), "{html}");
    assert!(root.join("build/override-marker.txt").is_file());

    let out = orionml(&root, &["build", "--builtin"]);
    assert!(
        out.status.success(),
        "build --builtin 失败：{}",
        stderr_of(&out)
    );
    let html = std::fs::read_to_string(root.join("build/index.html")).expect("读得动");
    assert!(!html.contains("extra-marker"), "{html}");
    assert!(!html.contains("extra-js-marker"), "{html}");
    assert!(!root.join("build/override-marker.txt").exists());
}
