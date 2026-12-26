//! Skills that are plain folders, put there by `gh skill` or by the `skills` program. Both write in one shared list, so
//! they take turns.
use super::{Ctx, FOLDERS, diff, json_in, read_json, real, short, skills_in};
use crate::ask::{Answer, End};
use crate::board::{EDITED, Item, State};
use crate::keep::{Job, entry, folder, staged};
use crate::sys::words_of;
use crate::why::{Why, explain, why};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

pub const GH: &str = "gh";
pub const SKILLS: &str = "skills";

pub struct Packed {
    pub dir: PathBuf,
    name: String,
    repo: String,
    /// Where it is in its repository. Without it, `gh` can only match it by the name of its folder.
    path: String,
    on_board: usize,
}

/// The skills `gh` installed, known by what it wrote at the top of each.
pub fn find(c: &Ctx) -> Vec<Packed> {
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for (agent, folder) in FOLDERS {
        for dir in skills_in(&c.home().join(folder)) {
            let (dir, about) = (real(&dir), about(&dir));
            let (Some(repo), true) = (about.get("github-repo"), !dir.join(".git").exists() && seen.insert(dir.clone())) else { continue };
            let name = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let version = about.get("github-tree-sha").map(|s| short(s)).unwrap_or_default();
            if let Some(on_board) = c.add(Item::new(GH, agent, name.clone(), version)) {
                if let Some(at) = about.get("github-pinned").filter(|p| !p.is_empty()) {
                    c.board.set(on_board, State::Skipped(format!("It is pinned to {at}.")));
                } else if c.asker.find("gh").is_none() {
                    c.board.set(on_board, c.without("gh"));
                } else {
                    let path = about.get("github-path").cloned().unwrap_or_default();
                    found.push(Packed { dir, name, repo: repo.clone(), path, on_board });
                }
            }
        }
    }
    found
}

/// The simple `key: value` lines at the top of a skill.
fn about(dir: &Path) -> HashMap<String, String> {
    let text = fs::read_to_string(dir.join("SKILL.md")).unwrap_or_default();
    let top = text.strip_prefix("---").and_then(|t| t.split_once("\n---")).map_or("", |(top, _)| top);
    let pairs = top.lines().filter_map(|l| l.split_once(": "));
    pairs.map(|(k, v)| (k.trim().to_string(), v.trim().trim_matches(['"', '\'']).to_string())).collect()
}

/// Whether someone changed the skill since the last run: its files say something else under the same version.
fn edited(c: &Ctx, id: usize, version: &str, dir: &Path) -> bool {
    let now = format!("{version} {}", words_of(dir).unwrap_or_default());
    let item = c.board.get(id);
    let past = c.memo(item.kind, &item.name, &item.agent).to_string();
    let edited = !version.is_empty() && past != now && past.split(' ').next() == Some(version);
    c.board.change(id, |i| i.memo = if edited { past } else { now });
    edited
}

/// The same, seen in the copy: an edit made after the first look and before the copy was made.
fn edited_since(c: &Ctx, id: usize, copy: &Path) -> bool {
    c.board.get(id).memo.split(' ').nth(1) != Some(&words_of(copy).unwrap_or_default())
}

pub fn with_gh(c: &Ctx, all: &[Packed]) {
    let list = c.home().join(".agents/.skill-lock.json");
    let mine: Vec<&Packed> = all.iter().filter(|p| {
        let keep = edited(c, p.on_board, about(&p.dir).get("github-tree-sha").map_or("", String::as_str), &p.dir);
        if keep {
            c.board.set(p.on_board, State::Skipped(EDITED.into()));
        }
        !keep
    }).collect();
    let (together, alone): (Vec<&Packed>, Vec<&Packed>) = mine.into_iter().partition(|p| !p.path.is_empty());
    if !together.is_empty() {
        match open(c, "gh", &list, &together) {
            Ok(job) => ask_gh(c, job, &together, true),
            // One folder that cannot be copied must not keep the others from their update.
            Err(_) => together.iter().for_each(|p| by_itself(c, &list, p)),
        }
    }
    for p in alone {
        by_itself(c, &list, p);
    }
}

/// The first half of the parts are the skills, the second half their entries in the list.
fn open(c: &Ctx, name: &str, list: &Path, all: &[&Packed]) -> std::io::Result<Job> {
    let folders = all.iter().map(|p| staged(&p.dir));
    Job::open(&c.asker.state, name, folders.chain(all.iter().map(|p| entry(list, &["skills", &p.name]))).collect())
}

fn by_itself(c: &Ctx, list: &Path, p: &Packed) {
    match open(c, &format!("gh-{}-{}", p.name, p.on_board), list, &[p]) {
        Ok(job) => ask_gh(c, job, &[p], false),
        Err(e) => c.no_copy(p.on_board, &e),
    }
}

/// `gh` sees only the copies. It names a skill after its folder, with the number of the copy before it when it was
/// given the folder above.
fn ask_gh(c: &Ctx, job: Job, all: &[&Packed], numbered: bool) {
    let late: Vec<bool> = all.iter().enumerate().map(|(i, p)| edited_since(c, p.on_board, job.copy(i))).collect();
    let above = job.copy(0).parent().unwrap_or(job.copy(0));
    let dir = if numbered { above.parent().unwrap_or(above) } else { above };
    let answer = c.asker.ask("gh", &["skill", "update", "--all", "--dir", &dir.to_string_lossy()], c.home(), Some(&job));
    let named = |i: usize| if numbered { format!("{i}/{}", all[i].name) } else { all[i].name.clone() };
    let said = |start: &str, i: usize| {
        let start = format!("{start} {}:", named(i));
        answer.all().lines().find_map(|l| l.split_once(&start).map(|(_, why)| why.trim().to_string()))
    };
    // Of a repository it cannot reach, gh names the first skill and is silent about the others.
    let lost: HashMap<&str, String> = (0..all.len()).rev().filter_map(|i| Some((all[i].repo.as_str(), said("Skipping", i)?))).collect();
    let old = ["unknown command", "unknown flag"].iter().any(|w| answer.err.contains(w));
    let spoke = answer.all().contains("All skills are up to date") || answer.all().contains("update(s) available") || !lost.is_empty() || (0..all.len()).any(|i| said("Not updating", i).is_some());
    for (i, p) in all.iter().enumerate() {
        let id = p.on_board;
        c.log(id, &answer);
        let undo = |then: State| c.undo(id, &job, &[all.len() + i], then);
        let updated = answer.out.lines().any(|l| l.trim_end().ends_with(&format!("Updated {}", named(i))));
        if late[i] {
            undo(State::Skipped(EDITED.into()));
        } else if old {
            undo(State::Failed(Why::yours("gh is too old to update skills.", Some("brew upgrade gh"))));
        } else if !matches!(answer.end, End::Exit(_)) {
            undo(State::Failed(why(&answer, None)));
        } else if let Some(why) = said("Failed to update", i).or_else(|| said("Not updating", i)).or_else(|| lost.get(p.repo.as_str()).cloned()) {
            undo(State::Failed(explain(&why)));
        } else if updated {
            taken(c, &job, i, p, all.len() + i);
        } else if spoke && !answer.all().contains(&format!("{} has no GitHub metadata", named(i))) {
            c.board.set(id, State::Unchanged);
        } else {
            undo(State::Failed(why(&answer, None)));
        }
    }
    c.close(job, &all.iter().map(|p| p.on_board).collect::<Vec<_>>());
}

/// Moves the updated copy in, when it is a whole skill with another version.
fn taken(c: &Ctx, job: &Job, i: usize, p: &Packed, listed: usize) {
    let id = p.on_board;
    let sha = |dir: &Path| about(dir).get("github-tree-sha").cloned().unwrap_or_default();
    let (from, to) = (sha(&p.dir), sha(job.copy(i)));
    if to.is_empty() || from == to {
        return c.undo(id, job, &[listed], State::Failed(Why::later("gh said it was updated, but nothing changed on the disk.")));
    }
    match job.take(i) {
        Ok(true) => {
            let text = diff(job.copy(i), &p.dir);
            c.board.change(id, |item| {
                item.diff = text;
                item.memo = format!("{to} {}", words_of(&p.dir).unwrap_or_default());
            });
            c.board.set(id, State::Updated { from: short(&from), to: short(&to) });
        }
        Ok(false) => {
            c.undo(id, job, &[listed], State::Skipped(EDITED.into()));
        }
        Err(e) => c.undo(id, job, &[listed], State::Failed(Why::later(format!("The new version could not be put in its place: {e}.")))),
    }
}

/// The rest of the shared list belongs to the `skills` program. It clears a folder before it fills it again.
pub fn with_skills(c: &Ctx, by_gh: &[Packed]) {
    let list = std::env::var_os("XDG_STATE_HOME").filter(|d| !d.is_empty()).map_or_else(|| c.home().join(".agents"), |d| PathBuf::from(d).join("skills")).join(".skill-lock.json");
    let known = read_json(&list);
    let mut mine = Vec::new();
    for (name, row) in known["skills"].as_object().into_iter().flatten() {
        let mut seen = HashSet::new();
        let places: Vec<(&str, PathBuf)> = FOLDERS.iter().map(|(agent, f)| (*agent, real(&c.home().join(f).join(name)))).filter(|(_, d)| d.is_dir() && !d.join(".git").exists() && seen.insert(d.clone())).collect();
        if by_gh.iter().any(|p| p.name == *name) || places.iter().any(|(_, d)| about(d).contains_key("github-repo")) {
            continue;
        }
        let agent = places.first().map_or("Shared", |(agent, _)| agent);
        let version = row["skillFolderHash"].as_str().unwrap_or_default().to_string();
        let Some(id) = c.add(Item::new(SKILLS, agent, name, short(&version))) else { continue };
        let Some((_, main)) = places.first() else {
            c.board.set(id, State::Skipped("Its folder is gone.".into()));
            continue;
        };
        if edited(c, id, &version, main) {
            c.board.set(id, State::Skipped(EDITED.into()));
            continue;
        }
        mine.push((id, name.clone(), version, places.iter().map(|(_, d)| d.clone()).collect::<Vec<_>>()));
    }
    if mine.is_empty() {
        return;
    }
    let (tool, first) = if c.asker.find("pnpm").is_some() { ("pnpm", "dlx") } else { ("npx", "-y") };
    if c.asker.find(tool).is_none() {
        return mine.iter().for_each(|(id, ..)| c.fail(*id, Why::yours("The program that updates it needs pnpm or npx, and neither is on this computer.", None)));
    }
    let mut open = Vec::new();
    for (id, name, version, places) in mine {
        let parts = places.iter().map(folder).chain([entry(&list, &["skills", &name])]).collect();
        match Job::open(&c.asker.state, &format!("skills-{name}"), parts) {
            Ok(job) if edited_since(c, id, job.copy(0)) => {
                c.close(job, &[id]);
                c.board.set(id, State::Skipped(EDITED.into()));
            }
            Ok(job) => open.push((id, name, version, places, job)),
            Err(e) => c.no_copy(id, &e),
        }
    }
    let Some((.., job)) = open.first() else { return };
    let names: Vec<&str> = open.iter().map(|o| o.1.as_str()).collect();
    let answer = c.asker.ask(tool, &[&[first, "skills", "update"], names.as_slice(), &["-g", "-y", "--json"]].concat(), c.home(), Some(job));
    let rows = json_in(&answer.out);
    for (id, name, version, places, job) in open {
        c.log(id, &answer);
        let row = rows.iter().flat_map(|r| r.as_array().into_iter().flatten()).find(|r| r["name"] == name.as_str());
        judge(c, id, &answer, row, &read_json(&list)["skills"][&name], &version, &places, &job);
        c.close(job, &[id]);
    }
}

#[expect(clippy::too_many_arguments, reason = "all of it is needed to judge one skill, and nothing else needs it")]
fn judge(c: &Ctx, id: usize, answer: &Answer, row: Option<&Value>, listed: &Value, before: &str, places: &[PathBuf], job: &Job) {
    let every: Vec<usize> = (0..=places.len()).collect();
    let undo = |then: State| c.undo(id, job, &every, then);
    let now = listed["skillFolderHash"].as_str().unwrap_or_default();
    let whole = places.iter().all(|d| d.join("SKILL.md").metadata().is_ok_and(|m| m.len() > 0));
    let same = (0..places.len()).all(|i| job.untouched(i));
    let main = &places[0];
    let (true, Some(row)) = (matches!(answer.end, End::Exit(_)), row) else { return undo(State::Failed(why(answer, None))) };
    match row["status"].as_str().unwrap_or_default() {
        "failed" => undo(State::Failed(why(answer, row["error"].as_str()))),
        "skipped" => {
            let why = row["reason"].as_str().unwrap_or("it did not say why").trim_end_matches('.');
            undo(State::Skipped(if why == "Deleted upstream" { "Its source no longer has it.".into() } else { format!("The skills program skipped it: {why}.") }));
        }
        "up_to_date" if same => c.board.set(id, State::Unchanged),
        "updated" | "up_to_date" if !whole => undo(State::Failed(Why::later("Only half of the new version arrived, so the old one stays."))),
        "updated" if same => undo(State::Failed(Why::later("The skills program said it was updated, but nothing changed on the disk."))),
        "updated" => {
            let text = diff(job.copy(0), main);
            c.board.change(id, |i| {
                i.diff = text;
                i.memo = format!("{now} {}", words_of(main).unwrap_or_default());
            });
            c.board.set(id, State::Updated { from: short(before), to: short(now) });
        }
        _ => undo(State::Failed(Why::later("The skills program did not say what became of it, so the old version stays."))),
    }
}
