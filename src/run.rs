//! One run: every tool in a lane of its own, so that none can stop another.
use crate::answer::Paint;
use crate::ask::Asker;
use crate::board::{Board, Item, State};
use crate::keep::recover;
use crate::state::{Past, Store};
use crate::sys;
use crate::tools::{Ctx, claude, clones, codex, gemini, packed};
use crate::why::Why;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

const TOOLS: [&str; 7] = ["claude", "codex", "gemini", "gh", "pnpm", "npx", "git"];

pub fn asker(store: &Store, home: &Path, past: &Past) -> Asker {
    let limit = std::env::var("SKILLS_UPDATE_LIMIT").ok().and_then(|s| s.parse().ok()).unwrap_or(120);
    Asker { home: home.to_path_buf(), path: path(home, past), state: store.dir.clone(), limit: Duration::from_secs(limit) }
}

/// Where the tools are. The daily job starts with almost no folders to look in, so the ones of the last run in a
/// terminal are added, and the usual ones after that.
fn path(home: &Path, past: &Past) -> String {
    if let Ok(only) = std::env::var("SKILLS_UPDATE_PATH") {
        return only;
    }
    let own = std::env::var("PATH").unwrap_or_default();
    let usual = [".local/bin", ".bun/bin", ".local/share/mise/shims", ".volta/bin", "Library/pnpm"].map(|d| home.join(d));
    let system = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin", "/sbin"].map(PathBuf::from);
    let mut all: Vec<PathBuf> = Vec::new();
    for dir in std::env::split_paths(&own).chain(std::env::split_paths(&past.path)).chain(usual).chain(system) {
        if dir.is_absolute() && !all.contains(&dir) {
            all.push(dir);
        }
    }
    std::env::join_paths(all).map(|p| p.to_string_lossy().into_owned()).unwrap_or(own)
}

pub fn tools_here(asker: &Asker) -> Vec<String> {
    TOOLS.iter().filter(|t| asker.find(t).is_some()).map(ToString::to_string).collect()
}

/// Updates everything, or only the named skills. The caller holds the lock.
pub fn update(asker: Asker, past: &Past, names: &[String], live: Option<Paint>) -> Vec<Item> {
    static FAULT: Mutex<String> = Mutex::new(String::new());
    std::panic::set_hook(Box::new(|fault| {
        *FAULT.lock().unwrap_or_else(PoisonError::into_inner) = fault.to_string();
    }));
    let state = asker.state.clone();
    let c = Ctx { asker, board: Board::new(live), wanted: names.to_vec(), past: past.raw_rows(), had: past.tools.clone() };
    let mut stuck = recover(&state);
    if !lanes(&c) {
        stuck = recover(&state);
    }
    let mut items = c.board.finish(sys::stopping());
    // Whatever was said about these, they are not whole.
    for s in stuck {
        let failed = State::Failed(Why::yours(s.to_string(), None));
        match items.iter_mut().find(|i| i.name == s.name && !matches!(i.state, State::Updated { .. })) {
            Some(item) => item.state = failed,
            None => items.push(Item { state: failed, ..Item::new("stuck", "", s.name, "") }),
        }
    }
    let fault = FAULT.lock().unwrap_or_else(PoisonError::into_inner);
    for i in
        items.iter_mut().filter(|i| i.log.is_empty() && matches!(&i.state, State::Failed(why) if why.text == crate::board::NOT_REACHED))
    {
        i.log.clone_from(&fault);
    }
    items
}

/// Runs the lanes side by side. False when one of them ended in a fault of this program.
fn lanes(c: &Ctx) -> bool {
    // A lane that breaks may have skills nobody has put on the board yet, so the lane itself goes on it.
    let lane = |name: &'static str, work: &dyn Fn()| {
        let whole = catch_unwind(AssertUnwindSafe(work)).is_ok();
        if !whole {
            c.board.add(Item::new("fault", "", name, ""));
        }
        whole
    };
    let (own, folders) = (OnceLock::new(), OnceLock::new());
    let mut whole = lane("skills in git", &|| drop(own.set(clones::find(c))));
    whole &= lane("skills from gh", &|| drop(folders.set(packed::find(c))));
    let (own, folders) = (own.get().map_or(&[][..], Vec::as_slice), folders.get().map_or(&[][..], Vec::as_slice));
    let (done, clones_done) = channel::<()>();
    std::thread::scope(|s| {
        let all = [
            s.spawn(move || lane("Claude Code plugins", &|| claude::update(c))),
            s.spawn(move || lane("Codex plugins", &|| codex::update(c))),
            s.spawn(move || lane("Gemini CLI extensions", &|| gemini::update(c))),
            s.spawn(move || {
                let _done = done;
                lane("skills in git", &|| clones::update(c, own))
            }),
            s.spawn(move || {
                // A clone can be a folder with other skills in it. Those wait until it has been moved into place.
                let inside: Vec<PathBuf> = folders.iter().map(|p| p.dir.clone()).chain([c.home().join(".agents/skills")]).collect();
                if clones::holds(own, &inside) {
                    let _ = clones_done.recv();
                }
                lane("skills from gh", &|| packed::with_gh(c, folders))
                    & lane("skills from npx skills", &|| packed::with_skills(c, folders))
            }),
        ];
        all.into_iter().fold(whole, |so_far, t| t.join().unwrap_or(false) & so_far)
    })
}
