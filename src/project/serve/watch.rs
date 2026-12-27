use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use crate::project::{Project, config, under};
use crate::server::http;

/// The paths to watch
pub(super) fn watched(project: &Project) -> Vec<PathBuf> {
    let mut paths = vec![
        project.pages_dir(),
        project.templates_dir(),
        project.root.join(config::FILE_NAME),
    ];
    for file in project
        .config
        .extra_css
        .iter()
        .chain(&project.config.extra_js)
        .chain(&project.config.favicon)
    {
        paths.push(under(&project.root, file));
    }
    paths
}

/// Watches several paths: keeps a snapshot of "file → size and modification time" and compares
/// it with a freshly scanned one
pub(super) struct Watch {
    paths: Vec<PathBuf>,
    seen: BTreeMap<PathBuf, (u64, SystemTime)>,
}

impl Watch {
    pub(super) fn new(paths: Vec<PathBuf>) -> Self {
        let seen = http::collect(&paths);
        Watch { paths, seen }
    }

    /// Wait for a change (or for the full `limit` if none arrives).
    ///
    /// This layer **only looks and never mutates** the snapshot — mutating it would leave `diff`
    /// unable to report "what changed". Sleeps in slices instead of one long sleep: `Ctrl-C` is
    /// the default way to exit, and a deep sleep cannot be woken by another thread
    pub(super) fn wait(&self, limit: Duration) {
        let step = Duration::from_millis(50);
        let mut waited = Duration::ZERO;
        while waited < limit {
            std::thread::sleep(step.min(limit - waited));
            waited += step;
            if http::collect(&self.paths) != self.seen {
                return;
            }
        }
    }

    /// Wait for it to **settle**: return only after `limit` milliseconds pass with no new changes.
    ///
    /// This does not compare against the same snapshot as [`Watch::wait`]: `wait` asks "is it
    /// still the same as what was last accepted", but a change has already happened and cannot be
    /// undone — using that as the criterion would make it "return as soon as a change is seen",
    /// defeating debouncing. Here we compare against **the previous look**: only when several looks
    /// in a row are identical has writing finished.
    ///
    /// It also cannot wait forever: if someone (or some process) really keeps writing, there must
    /// be a limit — if it is still not settled after `limit × 4`, build anyway and keep watching
    /// next round. The return value says whether this run actually waited until it settled.
    ///
    /// **Only looks and never mutates `seen`**: the snapshot must be left for [`Watch::diff`] to
    /// collect, since it compares against the old snapshot to determine "what changed"
    pub(super) fn settle(&self, limit: Duration) -> bool {
        let step = Duration::from_millis(50);
        let cap = limit.saturating_mul(4);
        let mut latest = http::collect(&self.paths);
        let mut quiet = Duration::ZERO;
        let mut waited = Duration::ZERO;

        while waited < cap {
            let nap = step.min(limit - quiet);
            std::thread::sleep(nap);
            waited += nap;

            let now = http::collect(&self.paths);
            if now == latest {
                quiet += nap;
                if quiet >= limit {
                    return true;
                }
            } else {
                latest = now;
                quiet = Duration::ZERO;
            }
        }
        // Still not settled at timeout: don't stay stuck here; build now and look again next round
        false
    }

    /// Scan once, accept this round's snapshot, and return the changed / added / removed paths
    ///
    /// **Deletions count as changes too**: a missing page is a change, and comparing only "what
    /// currently exists" cannot detect it
    pub(super) fn diff(&mut self) -> Option<Vec<PathBuf>> {
        let now = http::collect(&self.paths);
        let mut changed: Vec<PathBuf> = now
            .iter()
            .filter(|(path, mark)| self.seen.get(*path) != Some(*mark))
            .map(|(path, _)| path.clone())
            .collect();
        changed.extend(
            self.seen
                .keys()
                .filter(|path| !now.contains_key(*path))
                .cloned(),
        );
        changed.sort();
        self.seen = now;
        (!changed.is_empty()).then_some(changed)
    }
}
