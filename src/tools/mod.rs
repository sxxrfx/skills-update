//! One file for each way a skill can be updated. Each finds its skills, puts them on the board, and proves what became
//! of them by looking at the disk.
use crate::ask::{Answer, Asker};
use crate::board::{Board, Item, State};
use crate::keep::Job;
use crate::why::Why;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

pub mod claude;
pub mod clones;
pub mod codex;
pub mod gemini;
pub mod packed;

pub use clones::skills_in;

/// The folders where each agent looks for skills. The first one is read by several agents.
pub const FOLDERS: [(&str, &str); 10] = [
    ("Shared", ".agents/skills"),
    ("Claude Code", ".claude/skills"),
    ("Codex", ".codex/skills"),
    ("Gemini CLI", ".gemini/skills"),
    ("OpenCode", ".config/opencode/skills"),
    ("OpenCode", ".config/opencode/skill"),
    ("Cursor", ".cursor/skills"),
    ("GitHub Copilot", ".copilot/skills"),
    ("Windsurf", ".codeium/windsurf/skills"),
    ("Antigravity", ".gemini/antigravity/skills"),
];

/// Commands that show an agent is installed.
pub const AGENTS: [(&str, &str); 8] = [
    ("Claude Code", "claude"),
    ("Codex", "codex"),
    ("Gemini CLI", "gemini"),
    ("OpenCode", "opencode"),
    ("Cursor", "cursor-agent"),
    ("GitHub Copilot", "copilot"),
    ("Windsurf", "windsurf"),
    ("Antigravity", "antigravity"),
];

pub struct Ctx {
    pub asker: Asker,
    pub board: Board,
    /// Only these, when the person named some.
    pub wanted: Vec<String>,
    /// The skills of the last run, by kind and name.
    pub past: Vec<Value>,
    /// Tools that were there in the last run.
    pub had: Vec<String>,
}

impl Ctx {
    pub fn home(&self) -> &Path {
        &self.asker.home
    }

    pub fn wants(&self, name: &str) -> bool {
        self.wanted.is_empty() || self.wanted.iter().any(|w| w == name)
    }

    /// Puts a skill on the board, unless the person asked for others only.
    pub fn add(&self, item: Item) -> Option<usize> {
        self.wants(&item.name).then(|| self.board.add(item))
    }

    pub fn memo(&self, kind: &str, name: &str, agent: &str) -> &str {
        self.past
            .iter()
            .find(|r| r["kind"] == kind && r["name"] == name && r["agent"] == agent)
            .and_then(|r| r["memo"].as_str())
            .unwrap_or_default()
    }

    pub fn fail(&self, id: usize, why: Why) {
        self.board.set(id, State::Failed(why));
    }

    pub fn log(&self, id: usize, answer: &Answer) {
        self.board.change(id, |i| {
            let said: Vec<&str> = answer.err.lines().chain(answer.out.lines()).map(str::trim_end).filter(|l| !l.is_empty()).collect();
            let from = said.len().saturating_sub(12);
            i.log = std::iter::once(answer.line.as_str()).chain(said[from..].iter().copied()).collect::<Vec<_>>().join("\n");
        });
    }

    /// For a list of skills that cannot be read. Those of the last run are known, and what was learned about them has to
    /// be kept. `one` stands for them all when naming each would say the same thing many times.
    pub fn no_list(&self, kind: &'static str, one: &str, each: bool, why: &Why, answer: Option<&Answer>) {
        let failed = |item: Item| {
            let id = self.board.add(item);
            if let Some(answer) = answer {
                self.log(id, answer);
            }
            self.fail(id, why.clone());
        };
        let text = |r: &Value, key: &str| r[key].as_str().unwrap_or_default().to_string();
        let known: Vec<&Value> = self.past.iter().filter(|r| r["kind"] == kind && self.wants(&text(r, "name"))).collect();
        let named = !self.wanted.is_empty();
        // A name nobody knows may be on the list that could not be read.
        let missing =
            if named { self.wanted.iter().any(|w| !self.past.iter().any(|r| r["name"] == **w)) } else { !each || known.is_empty() };
        if named || each {
            known.iter().for_each(|r| failed(Item::new(kind, &text(r, "agent"), text(r, "name"), text(r, "version"))));
        }
        if missing {
            failed(Item::new("list", "", one, ""));
        }
    }

    /// The state of skills whose tool is not there. Once it was, that needs the person; later it is only mentioned.
    pub fn without(&self, tool: &str) -> State {
        if self.had.iter().any(|t| t == tool) {
            State::Failed(Why::yours(format!("{tool} is no longer on this computer."), None))
        } else {
            State::Skipped(format!("{tool} is not installed."))
        }
    }

    /// Undoes what a tool did, and then says what became of the skill. If undoing fails, that is the bigger news.
    pub fn undo(&self, id: usize, job: &Job, parts: &[usize], then: State) {
        match parts.iter().try_for_each(|p| job.put_back(*p)) {
            Ok(()) => self.board.set(id, then),
            Err(e) => self.fail(id, Why::yours(format!("The version before it could not be put back: {e}."), None)),
        }
    }

    /// Forgets the copies. A copy that cannot be deleted does not matter, but a job that stays open does.
    pub fn close(&self, job: Job, ids: &[usize]) {
        if !job.close() {
            for id in ids {
                self.fail(*id, Why::later("Its copies could not be put away, so the next run puts the old version back."));
            }
        }
    }

    /// For a copy that could not be made. Nothing was started, so nothing changed.
    pub fn no_copy(&self, id: usize, e: &std::io::Error) {
        self.fail(id, Why::later(format!("No safe copy could be made, so it was left alone: {e}.")));
    }
}

/// Runs `work` for every item, at most `most` at the same time.
pub fn beside<T: Sync>(items: &[T], most: usize, work: impl Fn(&T) + Sync) {
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..most.min(items.len()) {
            s.spawn(|| {
                while let Some(item) = items.get(next.fetch_add(1, Ordering::Relaxed)) {
                    work(item);
                }
            });
        }
    });
}

/// The JSON in what a tool printed, even with other lines around it.
pub fn json_in(text: &str) -> Option<Value> {
    if let Ok(v) = serde_json::from_str(text.trim()) {
        return Some(v);
    }
    let mut starts = text.rmatch_indices(['{', '[']).map(|(i, _)| i).filter(|i| *i == 0 || text.as_bytes()[i - 1] == b'\n');
    starts.find_map(|i| serde_json::Deserializer::from_str(&text[i..]).into_iter::<Value>().next()?.ok())
}

pub fn read_json(file: &Path) -> Value {
    fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null)
}

/// What changed between two versions, short enough to read.
pub fn diff(old: &Path, new: &Path) -> String {
    let Ok(done) = std::process::Command::new("/usr/bin/diff")
        .args(["-ruN", "-x", ".git", "-x", ".DS_Store", "-x", ".in_use"])
        .arg(old)
        .arg(new)
        .output()
    else {
        return String::new();
    };
    let text = crate::ask::plain(&String::from_utf8_lossy(&done.stdout));
    let mut lines: Vec<String> = Vec::new();
    for l in text.lines() {
        if let Some(path) = l.strip_prefix("+++ ") {
            let path = path.split('\t').next().unwrap_or(path);
            lines.push(format!("= {}", path.strip_prefix(&format!("{}/", new.display())).unwrap_or(path)));
        } else if !(l.starts_with("--- ") || l.starts_with("diff ") || l.starts_with('\\') || l.starts_with("Binary files ")) {
            lines.push(l.chars().take(200).collect());
        }
    }
    lines.truncate(120);
    lines.join("\n")
}

pub fn short(id: &str) -> String {
    id.chars().take(7).collect()
}

pub fn real(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}
