//! Codex keeps its plugins in marketplaces, and updates a marketplace as a whole.
use super::{Ctx, diff, json_in, read_json, short};
use crate::ask::End;
use crate::board::{Item, State};
use crate::keep::{Job, folder};
use crate::sys::System;
use crate::why::{Why, why};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const KIND: &str = "codex";
const AGENT: &str = "Codex";

pub fn update(c: &Ctx) {
    let root = c.asker.var("CODEX_HOME").map_or_else(|| c.home().join(".codex"), PathBuf::from).join(".tmp/marketplaces");
    if c.asker.find("codex").is_none() {
        for place in c.s().list(&root).unwrap_or_default() {
            let name = place.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if let Some(i) = (!name.starts_with('.')).then(|| c.add(Item::new(KIND, AGENT, name, ""))).flatten() {
                c.board.set(i, c.without("codex"));
            }
        }
        return;
    }
    let list = c.asker.ask("codex", &["plugin", "marketplace", "list", "--json"], c.home(), &[]);
    let Some(Value::Array(all)) = json_in(&list.out).map(|v| v["marketplaces"].clone()) else {
        return c.no_list(KIND, "Codex plugins", false, &why(&list, None), Some(&list));
    };
    let mut found = Vec::new();
    for m in all.iter().filter(|m| m["marketplaceSource"]["sourceType"] == "git") {
        let (Some(name), Some(root)) = (m["name"].as_str(), m["root"].as_str()) else { continue };
        let root = PathBuf::from(root);
        found.extend(c.add(Item::new(KIND, AGENT, name, short(&revision(c.s(), &root)))).map(|id| (id, name.to_string(), root)));
    }
    for (id, name, root) in found {
        one(c, id, &name, &root);
    }
}

fn revision(s: &dyn System, root: &Path) -> String {
    read_json(s, &root.join(".codex-marketplace-install.json"))["revision"].as_str().unwrap_or_default().to_string()
}

fn one(c: &Ctx, id: usize, name: &str, root: &Path) {
    let before = revision(c.s(), root);
    let job = match Job::open(c.s(), &c.asker.state, &format!("codex-{name}"), vec![folder(root)]) {
        Ok(job) => job,
        Err(e) => return c.no_copy(id, &e),
    };
    let answer = c.asker.ask("codex", &["plugin", "marketplace", "upgrade", name, "--json"], c.home(), &[&job]);
    c.log(id, &answer);
    let after = revision(c.s(), root);
    // Codex says "upgraded" also when it fetched the same thing again, so only the disk tells what is new.
    let said = json_in(&answer.out).unwrap_or_default();
    let chosen = said["selectedMarketplaces"].as_array().is_some_and(|a| a.iter().any(|m| m == name));
    let error =
        said["errors"].as_array().and_then(|a| a.first()).map(|e| e["message"].as_str().unwrap_or("It did not say what went wrong"));
    if answer.end != End::Exit(0) || !chosen || error.is_some() {
        c.undo(id, &job, &[0], State::Failed(why(&answer, error)));
    } else if after.is_empty() {
        c.undo(id, &job, &[0], State::Failed(Why::later("Only half of the new version arrived, so the old one stays.")));
    } else if after == before {
        c.board.set(id, State::Unchanged);
    } else {
        let text = diff(c.s(), job.copy(0), root);
        c.board.change(id, |i| i.diff = text);
        c.board.set(id, State::Updated { from: short(&before), to: short(&after) });
    }
    c.close(job, &[id]);
}
