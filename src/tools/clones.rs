//! Skill folders that are git clones. The new version is fetched into a copy, and the finished copy takes the place of
//! the folder in one move, so there is no moment with half a skill.
use super::{Ctx, FOLDERS, beside, diff, real, short};
use crate::ask::{Answer, End};
use crate::board::{EDITED, Item, State};
use crate::keep::{Job, staged};
use crate::sys::{Kind, System};
use crate::why::{Why, why};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub const KIND: &str = "clone";

pub struct Clone {
    pub dir: PathBuf,
    on_board: usize,
}

/// Every clone once, also when several agents reach it through links.
pub fn find(c: &Ctx) -> Vec<Clone> {
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for (agent, folder) in FOLDERS {
        let (s, base) = (c.s(), c.home().join(folder));
        // A whole skills folder can be one clone, or each skill can be its own.
        let dirs = if s.exists(&base.join(".git")) { vec![base.clone()] } else { super::skills_in(s, &base) };
        for dir in dirs.into_iter().filter(|d| s.exists(&d.join(".git"))) {
            let name = if dir == base { folder.to_string() } else { dir.file_name().unwrap_or_default().to_string_lossy().into_owned() };
            let dir = real(s, &dir);
            if seen.insert(dir.clone()) {
                found.extend(c.add(Item::new(KIND, agent, name, "")).map(|on_board| Clone { dir, on_board }));
            }
        }
    }
    found
}

pub fn update(c: &Ctx, all: &[Clone]) {
    beside(c.s(), all, 8, |clone| one(c, clone));
}

fn git(c: &Ctx, clone: &Clone, args: &[&str]) -> Answer {
    c.asker.ask("git", &[&["-C", &clone.dir.to_string_lossy()], args].concat(), c.home(), &[])
}

/// Changes that are the person's own. The Finder's notes are not.
fn edits(status: &str) -> bool {
    status.lines().any(|l| !l.starts_with('#') && !l.ends_with(".DS_Store"))
}

fn one(c: &Ctx, clone: &Clone) {
    let id = clone.on_board;
    let skip = |text: &str| c.board.set(id, State::Skipped(text.into()));
    let status = git(c, clone, &["status", "--porcelain=v2", "--branch"]);
    if !status.good() {
        c.log(id, &status);
        return c.fail(id, why(&status, None));
    }
    let said = |key: &str| status.out.lines().find_map(|l| l.strip_prefix(key)).unwrap_or_default().trim().to_string();
    let (before, branch) = (said("# branch.oid "), said("# branch.head "));
    c.board.change(id, |i| i.version = short(&before));
    if c.s().follow(&clone.dir.join(".git")).is_ok_and(|f| f.kind == Kind::File) {
        return skip("It is part of another clone. Update it there.");
    }
    if said("# branch.upstream ").is_empty() {
        return skip("It has no source to update from.");
    }
    if edits(&status.out) {
        return skip(EDITED);
    }
    let branch = format!("refs/heads/{branch}");
    let source = git(c, clone, &["for-each-ref", "--format=%(upstream:remotename) %(upstream:remoteref)", &branch]);
    let Some((remote, name)) = source.out.trim().split_once(' ') else {
        c.log(id, &source);
        return c.fail(id, why(&source, None));
    };
    let newest = git(c, clone, &["ls-remote", remote, name]);
    c.log(id, &newest);
    if !newest.good() {
        return c.fail(id, why(&newest, None));
    }
    let Some(newest) = newest.out.split_whitespace().next() else {
        return c.fail(id, Why::yours(format!("Its source no longer has the branch {}.", name.trim_start_matches("refs/heads/")), None));
    };
    // Also when the author took back what is already here.
    if newest == before || git(c, clone, &["merge-base", "--is-ancestor", newest, "HEAD"]).good() {
        return c.board.set(id, State::Unchanged);
    }
    pull(c, clone, &before, said("# branch.ab ").starts_with("+0 "));
}

/// `theirs` when nobody here has made a commit, so that a source with a new history can simply be followed.
fn pull(c: &Ctx, clone: &Clone, before: &str, theirs: bool) {
    let id = clone.on_board;
    let job = match Job::open(c.s(), &c.asker.state, &format!("clone-{}-{id}", c.board.get(id).name), vec![staged(&clone.dir)]) {
        Ok(job) => job,
        Err(e) => return c.no_copy(id, &e),
    };
    // An editor or a prompt may have been asking git about the clone just then. Its lock was copied, but nobody holds it
    // in the copy.
    let _ = c.s().remove(&job.copy(0).join(".git/index.lock"));
    let copy = job.copy(0).to_string_lossy().into_owned();
    let git = |args: &[&str]| c.asker.ask("git", &[&["-C", copy.as_str()], args].concat(), c.home(), &[&job]);
    // A clone can be told that its files are somewhere else. Then the copy would write in the original.
    let top = git(&["rev-parse", "--show-toplevel"]);
    if !top.good() {
        c.fail(id, why(&top, None));
        return c.close(job, &[id]);
    }
    if real(c.s(), top.out.trim().as_ref()) != real(c.s(), job.copy(0)) {
        c.fail(id, Why::yours("Its files are kept outside its folder, which this program does not update.", None));
        return c.close(job, &[id]);
    }
    // An edit made since the first look is in the copy, where it can be seen for certain.
    if edits(&git(&["status", "--porcelain"]).out) {
        c.board.set(id, State::Skipped(EDITED.into()));
        return c.close(job, &[id]);
    }
    let mut pulled = git(&["pull", "--ff-only", "--quiet"]);
    if theirs && !pulled.good() && git(&["merge-base", "--is-ancestor", "HEAD", "@{upstream}"]).end == End::Exit(1) {
        pulled = git(&["reset", "--hard", "--quiet", "@{upstream}"]);
    }
    c.log(id, &pulled);
    let (after, status) = (git(&["rev-parse", "HEAD"]), git(&["status", "--porcelain"]));
    if let Some(bad) = [&pulled, &after, &status].into_iter().find(|a| !a.good()) {
        c.fail(id, why(bad, None));
    } else if edits(&status.out) || after.out.trim() == before || after.out.trim().is_empty() {
        c.fail(id, Why::later("Only half of the new version arrived, so the old one stays."));
    } else {
        match job.take(0) {
            Ok(true) => {
                let text = diff(c.s(), job.copy(0), &clone.dir);
                c.board.change(id, |i| i.diff = text);
                c.board.set(id, State::Updated { from: short(before), to: short(after.out.trim()) });
            }
            Ok(false) => c.board.set(id, State::Skipped(EDITED.into())),
            Err(e) => c.fail(id, Why::later(format!("The new version could not be put in its place: {e}."))),
        }
    }
    c.close(job, &[id]);
}

/// Whether one of the clones is a folder that holds other skills on this list.
pub fn holds(all: &[Clone], others: &[PathBuf]) -> bool {
    all.iter().any(|clone| others.iter().any(|o| o.starts_with(&clone.dir)))
}

/// The skills an agent sees in a folder: its folders and links to folders, without the hidden and the managed ones.
pub fn skills_in(s: &dyn System, base: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = s.list(base).unwrap_or_default();
    all.retain(|p| s.is_dir(p) && p.file_name().is_some_and(|n| !n.to_string_lossy().starts_with('.') && n != "synced"));
    all.sort();
    all
}
