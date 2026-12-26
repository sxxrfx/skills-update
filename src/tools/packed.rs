//! Skills that are plain folders, put there by `gh skill` or by the `skills` program. Both write in one shared list, so
//! they take turns.
use super::{Ctx, FOLDERS, diff, json_in, read_json, real, short, skills_in};
use crate::ask::{Answer, End};
use crate::board::{EDITED, Item, State};
use crate::keep::{Job, entry, folder, is_far, staged};
use crate::sys::{can_empty, words_of};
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

/// The version of a skill, and what the files in each of its folders say.
fn memo(version: &str, dirs: &[&Path]) -> String {
    let mut words: Vec<String> = dirs.iter().map(|d| words_of(d).unwrap_or_default()).collect();
    words.sort();
    words.dedup();
    format!("{version} {}", words.join(" "))
}

/// Whether someone changed the skill since the last run: its files say something else under the same version.
fn edited(c: &Ctx, id: usize, version: &str, dirs: &[&Path]) -> bool {
    let now = memo(version, dirs);
    let item = c.board.get(id);
    let past = c.memo(item.kind, &item.name, &item.agent).to_string();
    let edited = !version.is_empty() && past.split(' ').next() == Some(version) && has_more(&now, &past);
    c.board.change(id, |i| i.memo = if edited { past } else { now });
    edited
}

fn has_more(now: &str, before: &str) -> bool {
    now.split(' ').any(|w| !before.split(' ').any(|b| b == w))
}

/// The same, seen in the copies: an edit made after the first look and before the copies were made.
fn edited_since(c: &Ctx, id: usize, copies: &[&Path]) -> bool {
    let before = c.board.get(id).memo;
    has_more(&memo(before.split(' ').next().unwrap_or_default(), copies), &before)
}

pub fn with_gh(c: &Ctx, all: &[Packed]) {
    let list = c.home().join(".agents/.skill-lock.json");
    let mine: Vec<&Packed> = all
        .iter()
        .filter(|p| {
            let keep = edited(c, p.on_board, about(&p.dir).get("github-tree-sha").map_or("", String::as_str), &[&p.dir]);
            if keep {
                c.board.set(p.on_board, State::Skipped(EDITED.into()));
            }
            !keep
        })
        .collect();
    let (together, alone): (Vec<&Packed>, Vec<&Packed>) =
        mine.into_iter().partition(|p| !p.path.is_empty() && !is_far(&c.asker.state, &p.dir));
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
    let late: Vec<bool> = all.iter().enumerate().map(|(i, p)| edited_since(c, p.on_board, &[job.copy(i)])).collect();
    let above = job.copy(0).parent().unwrap_or(job.copy(0));
    let dir = if numbered { above.parent().unwrap_or(above) } else { above };
    let answer = c.asker.ask("gh", &["skill", "update", "--all", "--dir", &dir.to_string_lossy()], c.home(), &[&job]);
    let named = |i: usize| if numbered { format!("{i}/{}", all[i].name) } else { all[i].name.clone() };
    let said = |start: &str, i: usize| {
        let start = format!("{start} {}:", named(i));
        answer.all().lines().find_map(|l| l.split_once(&start).map(|(_, why)| why.trim().to_string()))
    };
    let own = |i: usize| said("Failed to update", i).or_else(|| said("Not updating", i)).or_else(|| said("Skipping", i));
    // Of a repository it cannot reach, gh names the first skill and is silent about the others.
    let reached = |why: &String| why.contains("invalid repository metadata");
    let lost: HashMap<&str, String> =
        (0..all.len()).rev().filter_map(|i| Some((all[i].repo.as_str(), said("Skipping", i).filter(|why| !reached(why))?))).collect();
    let old = ["unknown command", "unknown flag"].iter().any(|w| answer.err.contains(w));
    let planned = |i: usize| answer.out.lines().any(|l| l.trim_start_matches([' ', '•', '*', '-']).starts_with(&format!("{} (", named(i))));
    // It ends with a failure when it named one. Without a name it broke off, and its silence means nothing.
    let done = answer.good() || (0..all.len()).any(|i| own(i).is_some());
    let spoke = done && (["All skills are up to date", "update(s) available"].iter().any(|w| answer.all().contains(w)) || !answer.good());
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
        } else if let Some(why) = own(i).or_else(|| lost.get(p.repo.as_str()).cloned()) {
            undo(State::Failed(explain(&why)));
        } else if updated {
            taken(c, &job, i, p, all.len() + i);
        } else if spoke && !planned(i) && !answer.all().contains(&format!("{} has no GitHub metadata", named(i))) {
            c.board.set(id, State::Unchanged);
        } else if done {
            undo(State::Failed(Why::later("gh did not say what became of it, so the old version stays.")));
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
                item.memo = memo(&to, &[&p.dir]);
            });
            c.board.set(id, State::Updated { from: short(&from), to: short(&to) });
        }
        Ok(false) => {
            c.undo(id, job, &[listed], State::Skipped(EDITED.into()));
        }
        Err(e) => c.undo(id, job, &[listed], State::Failed(Why::later(format!("The new version could not be put in its place: {e}.")))),
    }
}

/// A skill of the `skills` program, with everything of it that is on the disk.
struct Listed {
    on_board: usize,
    name: String,
    version: String,
    /// Its real folders. The first is its own, and other agents may have a copy.
    folders: Vec<PathBuf>,
    /// Links to those, which the program may make anew.
    links: Vec<PathBuf>,
}

/// The rest of the shared list belongs to the `skills` program. It clears a folder before it fills it again.
pub fn with_skills(c: &Ctx, by_gh: &[Packed]) {
    let list = std::env::var_os("XDG_STATE_HOME")
        .filter(|d| !d.is_empty())
        .map_or_else(|| c.home().join(".agents"), |d| PathBuf::from(d).join("skills"))
        .join(".skill-lock.json");
    let known = read_json(&list);
    if known.is_null() && list.exists() {
        return c.no_list(
            SKILLS,
            "Skills from npx skills",
            true,
            &Why::yours("The list of the skills program cannot be read.", None),
            None,
        );
    }
    let mut mine = Vec::new();
    for (name, row) in known["skills"].as_object().into_iter().flatten() {
        let mut seen = HashSet::new();
        // The folder of an agent can be a link as a whole, so that two of these are the same place.
        let all = FOLDERS.iter().map(|(agent, f)| (*agent, real(&c.home().join(f)).join(name)));
        let places: Vec<(&str, PathBuf)> = all.filter(|(_, d)| fs::symlink_metadata(d).is_ok() && seen.insert(d.clone())).collect();
        if by_gh.iter().any(|p| p.name == *name)
            || places.iter().any(|(_, d)| d.join(".git").exists() || about(d).contains_key("github-repo"))
        {
            continue;
        }
        let (links, folders): (Vec<PathBuf>, Vec<PathBuf>) = places.iter().map(|(_, d)| d.clone()).partition(|d| d.is_symlink());
        let agent = places.iter().find(|(_, d)| d.is_dir()).map_or("Shared", |(agent, _)| agent);
        let version = row["skillFolderHash"].as_str().unwrap_or_default().to_string();
        let Some(id) = c.add(Item::new(SKILLS, agent, name, short(&version))) else { continue };
        let skip = |text: &str| c.board.set(id, State::Skipped(text.into()));
        if links.iter().any(|l| l.is_dir() && !folders.contains(&real(l))) {
            skip("It is a link to a folder of your own, so that stays.");
        } else if folders.is_empty() {
            skip("Its folder is gone.");
        } else if edited(c, id, &version, &folders.iter().map(PathBuf::as_path).collect::<Vec<_>>()) {
            skip(EDITED);
        } else if !folders.iter().all(|d| can_empty(d)) {
            // The skills program ignores what it cannot delete, and copies the new files in between.
            c.fail(id, Why::yours("Something in its folder is locked, so it cannot be replaced.", None));
        } else {
            mine.push(Listed { on_board: id, name: name.clone(), version, folders, links });
        }
    }
    if mine.is_empty() {
        return;
    }
    let (tool, first) = if c.asker.find("pnpm").is_some() { ("pnpm", "dlx") } else { ("npx", "-y") };
    if c.asker.find(tool).is_none() {
        return mine.iter().for_each(|s| {
            c.fail(s.on_board, Why::yours("The program that updates it needs pnpm or npx, and neither is on this computer.", None))
        });
    }
    let mut open = Vec::new();
    for s in mine {
        let parts = s.folders.iter().chain(&s.links).map(folder).chain([entry(&list, &["skills", &s.name])]).collect();
        match Job::open(&c.asker.state, &format!("skills-{}", s.name), parts) {
            Ok(job) if edited_since(c, s.on_board, &(0..s.folders.len()).map(|i| job.copy(i)).collect::<Vec<_>>()) => {
                c.close(job, &[s.on_board]);
                c.board.set(s.on_board, State::Skipped(EDITED.into()));
            }
            Ok(job) => open.push((s, job)),
            Err(e) => c.no_copy(s.on_board, &e),
        }
    }
    if open.is_empty() {
        return;
    }
    let names: Vec<&str> = open.iter().map(|(s, _)| s.name.as_str()).collect();
    let jobs: Vec<&Job> = open.iter().map(|(_, job)| job).collect();
    let answer = c.asker.ask(tool, &[&[first, "skills", "update"], names.as_slice(), &["-g", "-y", "--json"]].concat(), c.home(), &jobs);
    let rows = json_in(&answer.out);
    for (s, job) in open {
        c.log(s.on_board, &answer);
        let row = rows.iter().flat_map(|r| r.as_array().into_iter().flatten()).find(|r| r["name"] == s.name.as_str());
        let now = read_json(&list)["skills"][&s.name]["skillFolderHash"].as_str().unwrap_or_default().to_string();
        judge(c, &s, &answer, row, &now, &job);
        c.close(job, &[s.on_board]);
    }
}

fn judge(c: &Ctx, s: &Listed, answer: &Answer, row: Option<&Value>, now: &str, job: &Job) {
    let (id, count) = (s.on_board, s.folders.len() + s.links.len());
    let every: Vec<usize> = (0..=count).collect();
    let undo = |then: State| c.undo(id, job, &every, then);
    let whole = s.folders.iter().chain(&s.links).all(|d| d.join("SKILL.md").metadata().is_ok_and(|m| m.len() > 0));
    let same = (0..s.folders.len()).all(|i| job.untouched(i));
    let main = &s.folders[0];
    let (true, Some(row)) = (matches!(answer.end, End::Exit(_)), row) else { return undo(State::Failed(why(answer, None))) };
    match row["status"].as_str().unwrap_or_default() {
        "failed" => undo(State::Failed(why(answer, row["error"].as_str()))),
        "skipped" => {
            let why = row["reason"].as_str().unwrap_or("it did not say why").trim_end_matches('.');
            undo(State::Skipped(if why == "Deleted upstream" {
                "Its source no longer has it.".into()
            } else {
                format!("The skills program skipped it: {why}.")
            }));
        }
        "up_to_date" if same => c.board.set(id, State::Unchanged),
        "updated" | "up_to_date" if !whole => {
            undo(State::Failed(Why::later("Only half of the new version arrived, so the old one stays.")))
        }
        "updated" if same => undo(State::Failed(Why::later("The skills program said it was updated, but nothing changed on the disk."))),
        "updated" => {
            let text = diff(job.copy(0), main);
            c.board.change(id, |i| {
                i.diff = text;
                i.memo = memo(now, &s.folders.iter().map(PathBuf::as_path).collect::<Vec<_>>());
            });
            c.board.set(id, State::Updated { from: short(&s.version), to: short(now) });
        }
        _ => undo(State::Failed(Why::later("The skills program did not say what became of it, so the old version stays."))),
    }
}
