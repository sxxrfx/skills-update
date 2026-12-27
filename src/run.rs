//! One run: every tool in a lane of its own, so that none can stop another.
use crate::answer::Paint;
use crate::ask::Asker;
use crate::board::{Board, Item, State};
use crate::keep::recover;
use crate::state::{Past, Store};
use crate::sys::System;
use crate::tools::{Ctx, claude, clones, codex, gemini, packed};
use crate::why::Why;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

const TOOLS: [&str; 7] = ["claude", "codex", "gemini", "gh", "pnpm", "npx", "git"];

/// `daily` is a run without a terminal, which gets what the last one had set.
pub fn asker<'a>(store: &Store<'a>, home: &Path, past: &Past, daily: bool) -> Asker<'a> {
    let s = store.s;
    let limit = s.var("SKILLS_UPDATE_LIMIT").and_then(|s| s.parse().ok()).unwrap_or(120);
    let settings = if daily { past.known_settings() } else { vec![] };
    Asker { s, home: home.to_path_buf(), path: path(s, home, past), state: store.dir.clone(), limit: Duration::from_secs(limit), settings }
}

/// Where the tools are. The daily job starts with almost no folders to look in, so the ones of the last run in a
/// terminal are added, and the usual ones after that.
fn path(s: &dyn System, home: &Path, past: &Past) -> String {
    if let Some(only) = s.var("SKILLS_UPDATE_PATH") {
        return only;
    }
    let own = s.var("PATH").unwrap_or_default();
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

/// The last fault of the program itself.
static FAULT: Mutex<String> = Mutex::new(String::new());

/// Keeps a fault for the answer, where a person sees it, in place of printing it in the middle of a run.
pub fn note_fault(fault: &std::panic::PanicHookInfo) {
    *FAULT.lock().unwrap_or_else(PoisonError::into_inner) = fault.to_string();
}

/// Updates everything, or only the named skills. The caller holds the lock.
pub fn update(asker: Asker, past: &Past, names: &[String], live: Option<Paint>) -> Vec<Item> {
    let (s, state) = (asker.s, asker.state.clone());
    let c = Ctx { asker, board: Board::new(s, live), wanted: names.to_vec(), past: past.raw_rows(), had: past.tools.clone() };
    let mut stuck = recover(s, &state);
    if !lanes(&c) {
        stuck = recover(s, &state);
    }
    let mut items = c.board.finish(s.stopping());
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
    let faults = AtomicBool::new(!whole);
    let run = |name: &'static str, work: &dyn Fn()| {
        if !lane(name, work) {
            faults.store(true, Ordering::Relaxed);
        }
    };
    let run = &run;
    let in_git = move || run("skills in git", &|| clones::update(c, own));
    let in_folders = move || {
        run("skills from gh", &|| packed::with_gh(c, folders));
        run("skills from npx skills", &|| packed::with_skills(c, folders));
    };
    let mut work: Vec<Box<dyn FnOnce() + Send>> = vec![
        Box::new(move || run("Claude Code plugins", &|| claude::update(c))),
        Box::new(move || run("Codex plugins", &|| codex::update(c))),
        Box::new(move || run("Gemini CLI extensions", &|| gemini::update(c))),
    ];
    // A clone can be a folder with other skills in it. Those wait until it has been moved into place.
    let inside: Vec<PathBuf> = folders.iter().map(|p| p.dir.clone()).chain([c.home().join(".agents/skills")]).collect();
    if clones::holds(own, &inside) {
        work.push(Box::new(move || {
            in_git();
            in_folders();
        }));
    } else {
        work.push(Box::new(in_git));
        work.push(Box::new(in_folders));
    }
    c.s().beside(work);
    !faults.into_inner()
}
