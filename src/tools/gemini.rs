//! Gemini CLI's extensions. It clears the old folder before it writes the new one, signs one file that lists them all,
//! and ends as if all went well when an extension could not be checked.
use super::{Ctx, diff, read_json};
use crate::board::{Item, State};
use crate::keep::{Job, file, folder};
use crate::sys::System;
use crate::why::{Why, explain, why};
use std::path::Path;

pub const KIND: &str = "gemini";
const AGENT: &str = "Gemini CLI";

pub fn update(c: &Ctx) {
    let (s, root) = (c.s(), c.home().join(".gemini"));
    let mut found = Vec::new();
    for dir in s.list(&root.join("extensions")).unwrap_or_default() {
        let (config, folder) = (dir.join("gemini-extension.json"), dir.file_name().unwrap_or_default().to_string_lossy().into_owned());
        if let Some(name) = read_json(s, &config)["name"].as_str() {
            found.extend(c.add(Item::new(KIND, AGENT, name, version(s, &dir))).map(|id| (id, name.to_string(), dir.clone())));
        } else if s.exists(&config) || c.past.iter().any(|r| r["kind"] == KIND && r["name"] == folder.as_str()) {
            // Gemini CLI leaves out what it cannot read, and does not say so in a way that ends up anywhere.
            if let Some(id) = c.add(Item::new(KIND, AGENT, folder, "")) {
                c.fail(id, Why::yours("Part of it is missing on this computer. Install it again.", None));
            }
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

fn version(s: &dyn System, dir: &Path) -> String {
    read_json(s, &dir.join("gemini-extension.json"))["version"].as_str().unwrap_or_default().to_string()
}

fn one(c: &Ctx, id: usize, name: &str, dir: &Path, signed: &Path) {
    let (s, before) = (c.s(), version(c.s(), dir));
    let job = match Job::open(s, &c.asker.state, &format!("gemini-{name}"), vec![folder(dir), file(signed)]) {
        Ok(job) => job,
        Err(e) => return c.no_copy(id, &e),
    };
    let answer = c.asker.ask("gemini", &["extensions", "update", name], c.home(), &[&job]);
    c.log(id, &answer);
    let all = answer.all();
    let says = |words: &str| all.contains(words);
    let quoted = format!("\"{name}\"");
    let bad = all.lines().find(|l| {
        let l = l.replace(&quoted, "").to_lowercase();
        ["fail", "error", "not found", "no git remotes", "unable to", "could not", "cannot"].iter().any(|w| l.contains(w))
    });
    let undo = |then: State| c.undo(id, &job, &[0, 1], then);
    if answer.good() && says("missing install metadata") {
        undo(State::Skipped("It has no source to update from.".into()));
    } else if !answer.good() {
        undo(State::Failed(why(&answer, None)));
    } else if let Some(line) = bad {
        undo(State::Failed(explain(line)));
    } else if says("successfully updated") && !version(s, dir).is_empty() && !job.untouched(0) {
        let text = diff(s, job.copy(0), dir);
        c.board.change(id, |i| i.diff = text);
        c.board.set(id, State::Updated { from: before, to: version(s, dir) });
    } else if says("already up to date") && job.untouched(0) {
        c.board.set(id, State::Unchanged);
    } else {
        undo(State::Failed(Why::later("Gemini CLI did not say what became of it, so the old version stays.")));
    }
    c.close(job, &[id]);
}
