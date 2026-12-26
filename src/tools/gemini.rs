//! Gemini CLI's extensions. It clears the old folder before it writes the new one, signs one file that lists them all,
//! and ends as if all went well when an extension could not be checked.
use super::{Ctx, diff, read_json};
use crate::board::{Item, State};
use crate::keep::{Job, file, folder};
use crate::why::{Why, explain, why};
use std::fs;
use std::path::Path;

pub const KIND: &str = "gemini";
const AGENT: &str = "Gemini CLI";

pub fn update(c: &Ctx) {
    let root = c.home().join(".gemini");
    let mut found = Vec::new();
    for e in fs::read_dir(root.join("extensions")).into_iter().flatten().flatten() {
        let config = read_json(&e.path().join("gemini-extension.json"));
        if let Some(name) = config["name"].as_str() {
            found.extend(c.add(Item::new(KIND, AGENT, name, version(&e.path()))).map(|id| (id, name.to_string(), e.path())));
        }
    }
    found.sort();
    for (id, name, dir) in found {
        if c.asker.find("gemini").is_none() {
            c.board.set(id, c.without("gemini"));
        } else {
            one(c, id, &name, &dir, &root.join("extension_integrity.json"));
        }
    }
}

fn version(dir: &Path) -> String {
    read_json(&dir.join("gemini-extension.json"))["version"].as_str().unwrap_or_default().to_string()
}

fn one(c: &Ctx, id: usize, name: &str, dir: &Path, signed: &Path) {
    let before = version(dir);
    let job = match Job::open(&c.asker.state, &format!("gemini-{name}"), vec![folder(dir), file(signed)]) {
        Ok(job) => job,
        Err(e) => return c.no_copy(id, &e),
    };
    let answer = c.asker.ask("gemini", &["extensions", "update", name], c.home(), Some(&job));
    c.log(id, &answer);
    let all = answer.all();
    let says = |words: &str| all.contains(words);
    let bad = all.lines().find(|l| { let l = l.to_lowercase(); ["fail", "error", "not found", "no git remotes", "unable to", "could not", "cannot"].iter().any(|w| l.contains(w)) });
    if answer.good() && says("missing install metadata") {
        c.undo(id, &job, &[0, 1], Why::later(""));
        c.board.set(id, State::Skipped("It has no source to update from.".into()));
    } else if !answer.good() {
        c.undo(id, &job, &[0, 1], why(&answer, None));
    } else if let Some(line) = bad {
        c.undo(id, &job, &[0, 1], explain(line));
    } else if says("successfully updated") && !version(dir).is_empty() && !job.untouched(0) {
        let text = diff(job.copy(0), dir);
        c.board.change(id, |i| i.diff = text);
        c.board.set(id, State::Updated { from: before, to: version(dir) });
    } else if says("already up to date") && job.untouched(0) {
        c.board.set(id, State::Unchanged);
    } else {
        c.undo(id, &job, &[0, 1], Why::later("Gemini CLI did not say what became of it, so the old version stays."));
    }
    c.close(job, &[id]);
}
