//! Claude Code's plugins. Each comes from a marketplace, and Claude calls a plugin up to date even when its
//! marketplace could not be refreshed, so the two are never judged apart.
use super::{Ctx, diff, json_in, read_json, real};
use crate::ask::{Answer, End};
use crate::board::{Item, State};
use crate::keep::{Job, at, entry, folder};
use crate::why::Why;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;

pub const KIND: &str = "claude";
const AGENT: &str = "Claude Code";

struct Plugin {
    id: String,
    scope: String,
    version: String,
    /// Where the command has to run for this scope.
    dir: PathBuf,
    folder: PathBuf,
    on_board: usize,
}

struct Places {
    plugins: PathBuf,
    record: PathBuf,
}

pub fn update(c: &Ctx) {
    let root = std::env::var_os("CLAUDE_CONFIG_DIR").map_or_else(|| c.home().join(".claude"), PathBuf::from);
    let plugins = root.join("plugins");
    let places = Places { record: plugins.join("installed_plugins.json"), plugins };
    if c.asker.find("claude").is_none() {
        for id in read_json(&places.record)["plugins"].as_object().into_iter().flat_map(|p| p.keys()) {
            let name = id.split('@').next().unwrap_or(id);
            if let Some(i) = c.add(Item::new(KIND, AGENT, name, "")) {
                c.board.set(i, c.without("claude"));
            }
        }
        return;
    }
    let list = c.asker.ask("claude", &["plugin", "list", "--json"], c.home(), None);
    let Some(Value::Array(all)) = json_in(&list.out) else {
        if let Some(i) = (!crate::sys::stopping()).then(|| c.add(Item::new(KIND, AGENT, "claude-plugins", ""))).flatten() {
            c.log(i, &list);
            c.fail(i, c.why(&list, None));
        }
        return;
    };
    let mut by_market: BTreeMap<String, Vec<Plugin>> = BTreeMap::new();
    for p in &all {
        if let Some((market, plugin)) = find(c, p, &all) {
            by_market.entry(market).or_default().push(plugin);
        }
    }
    let markets: Vec<&String> = by_market.keys().collect();
    let (tell, told) = channel::<(String, Answer)>();
    std::thread::scope(|s| {
        s.spawn(|| {
            let tell = tell;
            super::beside(&markets, 6, |m| {
                let answer = c.asker.ask("claude", &["plugin", "marketplace", "update", m, "--json"], c.home(), None);
                let _ = tell.send(((*m).clone(), answer));
            });
        });
        // Refreshing goes side by side. Updating goes one by one, because Claude keeps all plugins in one list.
        for (market, answer) in told {
            let good = json_in(&answer.out).filter(|v| v["outcome"] == "ok").is_some();
            for p in &by_market[&market] {
                if good {
                    one(c, &places, &market, p);
                } else {
                    c.log(p.on_board, &answer);
                    let words = json_in(&answer.out).and_then(|v| v["message"].as_str().map(str::to_string));
                    c.fail(p.on_board, c.why(&answer, words.as_deref()));
                }
            }
        }
    });
}

/// A plugin that can be updated, on the board. Plugins that are part of Claude Code itself are not skills to update.
fn find(c: &Ctx, p: &Value, all: &[Value]) -> Option<(String, Plugin)> {
    let id = p["id"].as_str()?;
    let (short, market) = id.rsplit_once('@').unwrap_or((id, ""));
    if market == "builtin" {
        return None;
    }
    let scope = p["scope"].as_str().unwrap_or("user");
    let project = p["projectPath"].as_str().map(PathBuf::from);
    let twice = all.iter().filter(|o| o["id"] == p["id"]).count() > 1;
    let name = match &project {
        Some(dir) if twice => format!("{short}:{}", dir.file_name().unwrap_or_default().to_string_lossy()),
        _ => short.to_string(),
    };
    let version = p["version"].as_str().unwrap_or_default();
    let on_board = c.add(Item::new(KIND, AGENT, name, version))?;
    let skip = |text: &str| {
        c.board.set(on_board, State::Skipped(text.into()));
        None
    };
    match &project {
        None if scope != "user" => return skip("It belongs to one project. Update it from there."),
        Some(dir) if !dir.exists() => return skip("The project it belongs to is gone."),
        _ if market.is_empty() => return skip("It has no source to update from."),
        _ => {}
    }
    let folder = PathBuf::from(p["installPath"].as_str().unwrap_or_default());
    Some((market.to_string(), Plugin { id: id.into(), scope: scope.into(), version: version.into(), dir: project.unwrap_or_else(|| c.home().to_path_buf()), folder, on_board }))
}

fn one(c: &Ctx, places: &Places, market: &str, p: &Plugin) {
    let (id, record) = (p.on_board, real(&places.record));
    let root = places.plugins.join("marketplaces").join(market);
    let (source, commit) = (source_of(&root, p), commit_of(&root));
    let row = installed(&record, p);
    let damaged = |row: &Value, fresh: bool| match &source {
        // An author can change files without a new version, so only the same commit can be compared file by file.
        Some(s) if fresh || (commit.is_some() && row["gitCommitSha"].as_str() == commit.as_deref()) => lacks(s, &folder_of(row)),
        _ => vec![],
    };
    // Claude has said this version is the newest one of this exact marketplace, and neither has changed since.
    let proof = |version: &str| source.as_ref().and(commit.as_ref()).map(|c| format!("{c} {version}")).unwrap_or_default();
    if !proof("").is_empty() && proof(&p.version) == c.memo(KIND, &c.board.get(id).name, AGENT) && folder_of(&row).is_dir() && damaged(&row, false).is_empty() {
        c.board.change(id, |i| i.memo = proof(&p.version));
        return c.board.set(id, State::Unchanged);
    }
    let Some(versions) = p.folder.parent().filter(|d| d.starts_with(&places.plugins)) else {
        return c.fail(id, Why::yours("Claude Code keeps it in a place this program does not know.", None));
    };
    let job = match Job::open(&c.asker.state, &format!("claude-{}-{}", p.id, p.scope), vec![folder(versions), entry(&record, &["plugins", &p.id])]) {
        Ok(job) => job,
        Err(e) => return c.no_copy(id, &e),
    };
    let answer = c.asker.ask("claude", &["plugin", "update", &p.id, "--scope", &p.scope, "--json"], &p.dir, Some(&job));
    c.log(id, &answer);
    let said = json_in(&answer.out).unwrap_or(Value::Null);
    let row = installed(&record, p);
    let (now, place) = (row["version"].as_str().unwrap_or_default().to_string(), folder_of(&row));
    let changed = now != p.version;
    // Claude takes a folder that is already there as it is, also when an earlier update was cut off inside it. It then
    // calls it up to date for ever, so what is missing is filled in here, from the same commit.
    let gaps = damaged(&row, changed);
    let filled = source.as_ref().is_none_or(|s| gaps.iter().all(|f| fill(&s.join(f), &place.join(f)).is_ok()));
    if said["shownCommand"].is_string() && said["outcome"] != "ok" {
        c.undo(id, &job, &[0, 1], Why::later(""));
        c.board.set(id, State::Skipped("Its update runs a command of its own. Look at it first with claude plugin update.".into()));
    } else if said["outcome"] != "ok" || !matches!(answer.end, End::Exit(_)) {
        c.undo(id, &job, &[0, 1], c.why(&answer, said["message"].as_str()));
    } else if !filled || !place.is_dir() {
        c.undo(id, &job, &[0, 1], Why::yours("Part of it is missing on this computer. Install it again.", None));
    } else if !changed && said["updateOutcome"] == "updated" {
        c.undo(id, &job, &[0, 1], Why::later("Claude Code said it was updated, but nothing changed on the disk."));
    } else {
        let old = job.copy(0).join(p.folder.file_name().unwrap_or_default());
        c.board.change(id, |i| {
            i.diff = if changed || !gaps.is_empty() { diff(&old, &place) } else { String::new() };
            i.memo = proof(&now);
        });
        let from = if changed { p.version.clone() } else { "damaged".into() };
        c.board.set(id, if changed || !gaps.is_empty() { State::Updated { from, to: now } } else { State::Unchanged });
    }
    c.close(job, &[id]);
}

fn folder_of(row: &Value) -> PathBuf {
    row["installPath"].as_str().unwrap_or_default().into()
}

/// What Claude's list says about this plugin now.
fn installed(record: &Path, p: &Plugin) -> Value {
    let all = read_json(record);
    let rows = at(&all, &["plugins", &p.id]).and_then(Value::as_array);
    let row = rows.into_iter().flatten().find(|r| r["scope"] == p.scope.as_str() && r["projectPath"].as_str().is_none_or(|d| Path::new(d) == p.dir));
    row.cloned().unwrap_or_default()
}

/// The plugin's folder inside its marketplace, when that is where it comes from.
fn source_of(market: &Path, p: &Plugin) -> Option<PathBuf> {
    let name = p.id.rsplit_once('@')?.0;
    let all = read_json(&market.join(".claude-plugin/marketplace.json"));
    let row = all["plugins"].as_array()?.iter().find(|r| r["name"] == name)?;
    Some(market.join(row["source"].as_str()?.strip_prefix("./")?)).filter(|d| d.is_dir())
}

/// Files of the source that are missing in the installed plugin, or were cut off while they were written.
fn lacks(source: &Path, installed: &Path) -> Vec<PathBuf> {
    let cut = |from: &Path, to: &Path| {
        let (Ok(whole), Ok(there)) = (fs::read(from), fs::read(to)) else { return !to.exists() };
        there.len() < whole.len() && whole.starts_with(&there)
    };
    let all = crate::sys::files(source).unwrap_or_default().into_iter().map(|(f, _)| f.strip_prefix(source).map(Path::to_path_buf).unwrap_or(f));
    all.filter(|f| !f.starts_with(".git") && cut(&source.join(f), &installed.join(f))).collect()
}

fn fill(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to.parent().unwrap_or(to))?;
    crate::sys::copy(&real(from), to)
}

/// Which state of the marketplace this is.
fn commit_of(market: &Path) -> Option<String> {
    if let Ok(sha) = fs::read_to_string(market.join(".gcs-sha")) {
        return Some(sha.trim().to_string());
    }
    let git = market.join(".git");
    let head = fs::read_to_string(git.join("HEAD")).ok()?;
    let Some(name) = head.trim().strip_prefix("ref: ") else { return Some(head.trim().to_string()) };
    if let Ok(sha) = fs::read_to_string(git.join(name)) {
        return Some(sha.trim().to_string());
    }
    let packed = fs::read_to_string(git.join("packed-refs")).ok()?;
    packed.lines().find_map(|l| l.strip_suffix(name)).map(|sha| sha.trim().to_string())
}
