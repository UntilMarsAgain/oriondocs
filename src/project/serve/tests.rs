use super::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use crate::project::Project;

use super::rebuild::pages_of;
use super::temp::{preview_name, temp_dir};

/// A project (the scaffold created by `init`)
fn scaffold() -> (tempfile::TempDir, Project) {
    let dir = tempfile::tempdir().expect("can create a temp directory");
    let root = dir.path().join("site");
    crate::project::init::run(&crate::cli::options::Init {
        dir: Some(root.clone()),
        name: Some("Test Site".to_string()),
    })
    .expect("can create");
    (dir, Project::load(&root).expect("this is a project"))
}

fn options() -> Build {
    Build {
        clean: false,
        strict: false,
        builtin: false,
        external_script: String::from("cdn"),
        jobs: 0,
        allow_outside: true,
    }
}

/// Building once bumps the counter — that is how the browser knows to refresh
#[test]
fn a_rebuild_bumps_the_counter_so_browsers_reload() {
    let (_dir, project) = scaffold();
    let generation = http::generation();
    let cache = project.site_dir();
    let root = http::Root::new(cache.join(turn_dir(0)));

    rebuild(&project, &options(), &cache, &root, &generation, 0);
    let first = generation.load(Ordering::Relaxed);
    assert!(first > 0, "a finished build should bump the counter once");

    rebuild(&project, &options(), &cache, &root, &generation, 1);
    assert!(
        generation.load(Ordering::Relaxed) > first,
        "the second build bumped it again"
    );
}

/// **Switch roots instead of wiping**: each build goes into its own subdirectory, and the pointer
/// moves only after writing finishes.
///
/// This pins down a real bug: previously every build ran `remove_dir_all` on the directory being
/// served, while an HTTP thread could be in `File::open` on it at any moment — during that window
/// a request would either get `ENOENT` (CSS suddenly missing) or a half-written HTML file
#[test]
fn the_directory_being_served_is_never_wiped_out_from_under_readers() {
    let (_dir, project) = scaffold();
    let generation = http::generation();
    let cache = project.site_dir();
    let root = http::Root::new(cache.join(turn_dir(0)));

    rebuild(&project, &options(), &cache, &root, &generation, 0);
    let serving = root.serving();
    assert!(
        serving.join("index.html").is_file(),
        "the first build should succeed: {}",
        serving.display()
    );

    // Second build: **not a single byte of the directory being served may change**
    let before: Vec<_> = walk(&serving)
        .into_iter()
        .map(|one| (one.0, one.1))
        .collect();
    rebuild(&project, &options(), &cache, &root, &generation, 1);
    let after: Vec<_> = walk(&serving)
        .into_iter()
        .map(|one| (one.0, one.1))
        .collect();
    assert_eq!(
        before, after,
        "the previous build was modified — it may still be read"
    );

    // The pointer moves to the new build, and the new build is complete
    let moved = root.serving();
    assert_ne!(moved, serving, "the pointer should move to the new build");
    assert!(
        moved.join("index.html").is_file(),
        "the new build should be complete: {}",
        moved.display()
    );
}

/// A manifest of all resources (relative path + contents), used to check whether anything was touched
fn walk(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let mut queue = vec![dir.to_path_buf()];
    while let Some(at) = queue.pop() {
        let Ok(entries) = std::fs::read_dir(&at) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if path.is_dir() {
                queue.push(path);
            } else if let Ok(bytes) = std::fs::read(&path) {
                out.push((path.strip_prefix(dir).unwrap_or(&path).to_path_buf(), bytes));
            }
        }
    }
    out.sort();
    out
}

/// Debouncing really waits: even when nobody is writing anymore, it must **wait out the whole
/// window** before reporting stable.
///
/// This used to call `wait` — it returned immediately upon seeing a change, so the `SETTLE` pass
/// came back after a single tick, and the promised "wait for it to settle" never happened. This
/// test pins down that moment
#[test]
fn settle_waits_out_its_whole_window_before_reporting_stable() {
    let dir = tempfile::tempdir().expect("can create a temp directory");
    let path = dir.path().join("page.md");
    std::fs::write(&path, "# One").expect("can write");
    let watch = Watch::new(vec![path]);

    let started = std::time::Instant::now();
    let stable = watch.settle(SETTLE);
    assert!(stable, "nobody is writing anymore; it should be stable");
    assert!(
        started.elapsed() >= SETTLE,
        "only waited {:?}; the whole window was not completed",
        started.elapsed()
    );
}

/// Constant writing still has to end somewhere: once the cap is reached, build anyway instead of
/// hanging here
#[test]
fn settle_gives_up_instead_of_waiting_forever() {
    let dir = tempfile::tempdir().expect("can create a temp directory");
    let path = dir.path().join("page.md");
    std::fs::write(&path, "# One").expect("can write");
    let watch = Watch::new(vec![path.clone()]);

    // Write every 20 ms, and **make each write a different length** — size alone reveals the
    // change, without having to gamble on filesystem timestamp precision
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let writer = {
        let stop = std::sync::Arc::clone(&stop);
        let path = path.clone();
        std::thread::spawn(move || {
            let mut size = 1usize;
            while !stop.load(Ordering::Relaxed) {
                size += 1;
                let _ = std::fs::write(&path, "change".repeat(size));
                std::thread::sleep(Duration::from_millis(20));
            }
        })
    };

    let started = std::time::Instant::now();
    let stable = watch.settle(SETTLE);
    stop.store(true, Ordering::Relaxed);
    writer.join().expect("writer thread stops");

    assert!(!stable, "writing continuously; should not report stable");
    // The cap is `limit × 4`: if it hangs, this check would wait forever
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "waited too long"
    );
}

/// Built pages must actually contain the "refresh on change" script, and **a regular build must
/// not**
#[test]
fn the_reload_script_shows_up_only_under_serve() {
    let (_dir, project) = scaffold();
    // Do a regular build first so there is an output without the script to compare against
    crate::project::build::build_into(
        &project,
        &Build {
            clean: false,
            strict: false,
            builtin: false,
            external_script: String::from("cdn"),
            jobs: 0,
            allow_outside: false,
        },
        &project.site_dir(),
    )
    .expect("build succeeds");

    let built = std::fs::read_to_string(project.site_dir().join("index.html")).expect("can read");
    assert!(
        !built.contains("__orionml"),
        "the build output should not contain the script: {built}"
    );

    let preview = project.root.join("preview");
    let root = http::Root::new(preview.join(turn_dir(0)));
    rebuild(
        &project,
        &options(),
        &preview,
        &root,
        &http::generation(),
        0,
    );
    let served =
        std::fs::read_to_string(preview.join(turn_dir(0)).join("index.html")).expect("can read");
    assert!(
        served.contains("__oriondocs/events"),
        "the preview should keep the live connection open: {served}"
    );
    assert!(
        served.contains(r#"data-orionml-runtime="live-reload""#),
        "the live-reload script should also carry runtime info: {served}"
    );
    assert!(
        served.contains(r#"data-orionml-version="0.1.0""#),
        "{served}"
    );
}

/// Every page must have it — including deeply nested pages
#[test]
fn every_page_gets_the_reload_script() {
    let (_dir, project) = scaffold();
    let deep = project.pages_dir().join("guide");
    std::fs::create_dir_all(&deep).expect("can create");
    std::fs::write(deep.join("install.orionml"), "# Install\n").expect("can write");

    let preview = project.root.join("preview");
    let root = http::Root::new(preview.join(turn_dir(0)));
    rebuild(
        &project,
        &options(),
        &preview,
        &root,
        &http::generation(),
        0,
    );

    let pages = pages_of(&preview.join(turn_dir(0)));
    assert!(pages.len() >= 3, "{pages:?}");
    for page in pages {
        let html = std::fs::read_to_string(&page).expect("can read");
        assert!(
            html.contains("__oriondocs/events"),
            "{} is missing the script",
            page.display()
        );
    }
}

/// Watched paths must cover pages, templates, config, plus the files named in config
/// (`extra_css` / `extra_js` / `favicon` — they are read on every site build)
#[test]
fn the_watched_paths_cover_everything_a_build_reads() {
    let (_dir, project) = scaffold();
    std::fs::write(project.root.join("my.css"), "/* mine */").expect("can write");
    std::fs::create_dir_all(project.root.join("assets")).expect("can create");
    std::fs::write(project.root.join("assets/icon.svg"), "<svg/>").expect("can write");
    std::fs::write(
            project.root.join("oriondocs.toml"),
            "site_name = \"Alpha\"\npages_dir = \"pages\"\ntemplates_dir = \"templates\"\nbuild_dir = \"build\"\nindex = \"index\"\nextra_css = [\"my.css\"]\nfavicon = \"assets/icon.svg\"\n",
        )
        .expect("can write");

    let project = Project::load(&project.root).expect("can read");
    let listed: Vec<String> = watched(&project)
        .iter()
        .map(|one| one.display().to_string())
        .collect();
    for expected in [
        "pages",
        "templates",
        "oriondocs.toml",
        "my.css",
        "assets/icon.svg",
    ] {
        assert!(
            listed.iter().any(|one| one.ends_with(expected)),
            "not watching {expected}: {listed:?}"
        );
    }
}

/// A one-character edit, an addition, and a deletion must all be noticed
#[test]
fn a_changed_added_or_removed_file_is_all_noticed() {
    let dir = tempfile::tempdir().expect("can create a temp directory");
    let pages = dir.path().join("pages");
    std::fs::create_dir_all(&pages).expect("can create");

    let mut watch = Watch::new(vec![pages.clone()]);
    assert!(watch.diff().is_none(), "no changes at first");

    let page = pages.join("a.orionml");
    std::fs::write(&page, "one").expect("can write");
    assert!(watch.diff().is_some(), "addition was not detected");

    std::fs::write(&page, "changed").expect("can write");
    assert!(watch.diff().is_some(), "modification was not detected");

    std::fs::remove_file(&page).expect("can delete");
    assert!(watch.diff().is_some(), "deletion was not detected");
    assert!(
        watch.diff().is_none(),
        "once accepted, it should be recorded"
    );
}

/// **Which** files were noticed — report them to the author so they know what the tool saw
#[test]
fn the_changed_files_are_named() {
    let dir = tempfile::tempdir().expect("can create a temp directory");
    let pages = dir.path().join("pages");
    std::fs::create_dir_all(&pages).expect("can create");
    let mut watch = Watch::new(vec![pages.clone()]);

    std::fs::write(pages.join("a.orionml"), "one").expect("can write");
    std::fs::write(pages.join("b.orionml"), "two").expect("can write");

    let changed = watch.diff().expect("there are changes");
    assert_eq!(changed.len(), 2, "{changed:?}");
    assert!(
        changed
            .iter()
            .all(|one| one.to_string_lossy().ends_with(".orionml")),
        "{changed:?}"
    );
}

/// The preview temp directory is fresh every time — leftovers from the previous run are cleared
#[test]
fn the_preview_directory_is_fresh_every_time() {
    let dir = tempfile::tempdir().expect("can create a temp directory");
    std::env::set_current_dir(dir.path()).expect("can switch into");
    // temp_dir uses the process ID, so this test can only verify "no error + empty directory"
    let preview = temp_dir().expect("can create");
    assert!(preview.is_dir());
    assert!(
        std::fs::read_dir(&preview)
            .expect("can read")
            .next()
            .is_none(),
        "leftovers from the previous run should be cleared"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&preview)
            .expect("can read")
            .permissions()
            .mode();
        assert_eq!(
            mode & 0o777,
            0o700,
            "the preview directory should be readable and writable only by its owner"
        );
    }
    let again = temp_dir().expect("can create");
    assert_eq!(preview, again);
}

/// **ASCII only** in the directory name — the path from `std::env::temp_dir()` is reinterpreted by
/// the system using its own encoding, and non-ASCII characters in the middle are most likely to
/// turn into mojibake at that step, so `exists` and `remove_dir_all` would not refer to the same
/// directory
#[test]
fn the_preview_directory_name_is_pure_ascii() {
    let name = preview_name();
    assert!(
        name.is_ascii(),
        "directory name should not contain non-ASCII characters: {name}"
    );
    assert!(name.starts_with("oriondocs-preview-"), "{name}");
    assert!(
        name.ends_with(&std::process::id().to_string()),
        "name should include the process ID (two previews are independent): {name}"
    );
}

/// Per-build directory names are ASCII only too: they also end up on the filesystem
#[test]
fn the_turn_directory_name_is_pure_ascii() {
    for turn in [0, 1, 7, 42] {
        let name = turn_dir(turn);
        assert!(
            name.is_ascii(),
            "directory name should not contain non-ASCII characters: {name}"
        );
        assert!(name.starts_with("turn-"), "{name}");
    }
}

/// When the requested port is busy, probe upward for a free port and return the actual port
#[test]
fn a_busy_port_is_skipped_for_a_free_one() {
    let busy = TcpListener::bind(("127.0.0.1", 0)).expect("occupy a port first");
    let occupied = busy.local_addr().expect("has an address").port();
    if occupied == u16::MAX {
        return;
    }
    let (listener, probed) =
        bind_listener("127.0.0.1", occupied).expect("should probe and find a free port");
    let actual = listener.local_addr().expect("has an address").port();
    assert_ne!(actual, occupied);
    assert_eq!(probed, Some(actual));
    assert!(actual > occupied);
    drop(busy);
}

/// Port 0 lets the OS pick, without marking it as a "probed port switch"
#[test]
fn port_zero_lets_the_os_pick_without_marking_a_probe() {
    let (listener, probed) = bind_listener("127.0.0.1", 0).expect("the OS should pick one");
    assert!(probed.is_none());
    assert_ne!(listener.local_addr().expect("has an address").port(), 0);
}
