//! What the program remembers between runs, in one file that is always replaced as a whole.
use crate::board::{Item, State};
use crate::keep::{Stuck, any_open, recover};
use crate::sys;
use crate::why::Why;
use serde_json::{Value, json};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// One skill as the last run left it.
#[derive(Clone, Debug)]
pub struct Row {
    pub name: String,
    pub agent: String,
    pub kind: String,
    pub version: String,
    pub state: State,
    /// When it was tried, or when it was updated if that was not shown to anyone yet.
    pub at: i64,
    /// On how many days in a row it failed.
    pub days: u64,
    /// Whether the person has seen this result.
    pub seen: bool,
    pub log: String,
    pub diff: String,
    pub memo: String,
}

impl Row {
    /// Waiting will not repair it, or has not so far.
    pub fn needs_you(&self) -> bool {
        matches!(&self.state, State::Failed(why) if why.needs_you || (self.days >= 3 && !why.offline))
    }

    fn to_json(&self) -> Value {
        let mut row =
            json!({"name": self.name, "agent": self.agent, "kind": self.kind, "version": self.version, "state": word(&self.state)});
        match &self.state {
            State::Updated { from, to } => (row["from"], row["to"]) = (json!(from), json!(to)),
            State::Skipped(why) => row["why"] = json!(why),
            State::Failed(why) => row["why"] = why.to_json(),
            _ => {}
        }
        for (key, value) in [
            ("at", json!(self.at)),
            ("days", json!(self.days)),
            ("seen", json!(self.seen)),
            ("log", json!(self.log)),
            ("diff", json!(self.diff)),
            ("memo", json!(self.memo)),
        ] {
            row[key] = value;
        }
        row
    }

    fn from_json(v: &Value) -> Row {
        let text = |key: &str| v[key].as_str().unwrap_or_default().to_string();
        let state = match v["state"].as_str() {
            Some("updated") => State::Updated { from: text("from"), to: text("to") },
            Some("unchanged") => State::Unchanged,
            Some("skipped") => State::Skipped(text("why")),
            Some("failed") => State::Failed(Why::from_json(&v["why"])),
            _ => State::NotTried,
        };
        Row {
            name: text("name"),
            agent: text("agent"),
            kind: text("kind"),
            version: text("version"),
            state,
            at: v["at"].as_i64().unwrap_or(0),
            days: v["days"].as_u64().unwrap_or(0),
            seen: v["seen"] != false,
            log: text("log"),
            diff: text("diff"),
            memo: text("memo"),
        }
    }
}

pub fn word(state: &State) -> &'static str {
    match state {
        State::NotTried => "not checked",
        State::Unchanged => "unchanged",
        State::Updated { .. } => "updated",
        State::Skipped(_) => "skipped",
        State::Failed(_) => "failed",
    }
}

/// One day of runs, for the picture in `daily`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Day {
    pub number: i64,
    pub updated: u64,
    pub failed: u64,
}

#[derive(Clone, Default, Debug)]
pub struct Past {
    pub rows: Vec<Row>,
    /// When the last run ended.
    pub when: i64,
    /// When a run last tried everything, and how many times that has happened.
    pub full: i64,
    pub count: u64,
    pub days: Vec<Day>,
    pub tools: Vec<String>,
    /// The folders a terminal looks for commands in. The daily run has no terminal, so it uses these.
    pub path: String,
    /// What a terminal has set about where the tools keep their things, for the same reason.
    pub settings: Vec<(String, String)>,
}

/// Where the tools keep their things. Nothing in here is a secret.
const SETTINGS: [&str; 7] =
    ["XDG_STATE_HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "CLAUDE_CONFIG_DIR", "CODEX_HOME", "GH_CONFIG_DIR", "PNPM_HOME"];

/// What one run was.
pub struct Run {
    pub items: Vec<Item>,
    /// Only the skills that were named.
    pub named: bool,
    /// By the daily job, so nobody has seen it yet.
    pub daily: bool,
    pub now: i64,
}

impl Past {
    pub fn raw_rows(&self) -> Vec<Value> {
        self.rows.iter().map(Row::to_json).collect()
    }

    /// Remembers what this terminal has set.
    pub fn learn(&mut self) {
        self.path = std::env::var("PATH").unwrap_or_default();
        self.settings =
            SETTINGS.iter().filter_map(|k| Some(((*k).to_string(), std::env::var(k).ok().filter(|v| !v.is_empty())?))).collect();
    }

    /// Gives the daily run what a terminal has set.
    pub fn use_settings(&self) {
        for (key, value) in self.settings.iter().filter(|(k, _)| SETTINGS.contains(&k.as_str()) && std::env::var_os(k).is_none()) {
            // SAFETY: the program has only one thread when this is called, right after it started.
            unsafe { std::env::set_var(key, value) };
        }
    }

    /// Adds a run. What the daily run updated stays news until someone has seen it.
    pub fn add(&mut self, run: &Run) {
        let today = day(run.now);
        let count = |want: fn(&State) -> bool| run.items.iter().filter(|i| want(&i.state)).count() as u64;
        let (updated, failed) = (count(|s| matches!(s, State::Updated { .. })), count(|s| matches!(s, State::Failed(_))));
        match self.days.last_mut().filter(|d| d.number == today) {
            Some(d) => (d.updated, d.failed) = (d.updated + updated, if run.named { d.failed.max(failed) } else { failed }),
            None => self.days.push(Day { number: today, updated, failed }),
        }
        self.days.retain(|d| d.number > today - 14);
        let rows: Vec<Row> = run.items.iter().map(|i| self.row(i, run)).collect();
        if run.named {
            // Everything of this name was tried, so all of it is replaced together.
            self.rows.retain(|old| !rows.iter().any(|r| same(r, &old.name, &old.kind, &old.agent)));
            self.rows.extend(rows);
        } else {
            self.rows = rows;
            if run.items.iter().all(|i| i.state != State::NotTried) {
                (self.full, self.count) = (run.now, self.count + 1);
            }
        }
        self.rows.sort_by(|a, b| (&a.name, &a.agent).cmp(&(&b.name, &b.agent)));
        self.when = run.now;
    }

    fn row(&self, i: &Item, run: &Run) -> Row {
        let past = self.rows.iter().find(|r| same(r, &i.name, i.kind, &i.agent));
        let news = past.filter(|p| !p.seen && matches!(p.state, State::Updated { .. }));
        let mut row = Row {
            name: i.name.clone(),
            agent: i.agent.clone(),
            kind: i.kind.to_string(),
            version: i.version.clone(),
            state: i.state.clone(),
            at: run.now,
            days: 0,
            seen: !run.daily,
            log: i.log.clone(),
            diff: i.diff.clone(),
            memo: i.memo.clone(),
        };
        match (&mut row.state, news, past) {
            (State::Unchanged | State::NotTried, Some(p), _) => (row.state, row.at, row.diff) = (p.state.clone(), p.at, p.diff.clone()),
            (State::Updated { from, .. }, Some(Row { state: State::Updated { from: first, .. }, .. }), _) => from.clone_from(first),
            (State::Failed(_), _, Some(p)) if matches!(p.state, State::Failed(_)) => {
                row.days = p.days + u64::from(day(p.at) != day(run.now))
            }
            (State::Failed(_), ..) => row.days = 1,
            _ => {}
        }
        // What nobody could look at this time is remembered as it was.
        if row.memo.is_empty() {
            row.memo = past.map(|p| p.memo.clone()).unwrap_or_default();
        }
        row
    }
}

fn same(r: &Row, name: &str, kind: &str, agent: &str) -> bool {
    r.name == name && r.kind == kind && r.agent == agent
}

/// The number of a day where the person is, so that two runs in one night count as two days only after midnight.
pub fn day(at: i64) -> i64 {
    (at + sys::local(at).tm_gmtoff).div_euclid(86_400)
}

/// What an earlier run left behind.
#[derive(Clone, Debug)]
pub struct Left {
    /// It ended before it was done.
    pub cut_off: bool,
    /// What could not be put back this time either.
    pub stuck: Vec<Stuck>,
}

pub struct Store {
    pub dir: PathBuf,
}

impl Store {
    /// Always the same folder, whatever a terminal has set. The daily run sees none of that, and both need one lock.
    pub fn open(home: &Path) -> io::Result<Store> {
        let dir = home.join(".local/state/skills-update");
        fs::create_dir_all(dir.join("open"))?;
        Ok(Store { dir })
    }

    fn file(&self) -> PathBuf {
        self.dir.join("state.json")
    }

    fn running(&self) -> PathBuf {
        self.dir.join("running")
    }

    pub fn load(&self) -> Past {
        let all: Value = fs::read_to_string(self.file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let list = |key: &str| all[key].as_array().cloned().unwrap_or_default();
        Past {
            rows: list("skills").iter().map(Row::from_json).collect(),
            when: all["when"].as_i64().unwrap_or(0),
            full: all["full"].as_i64().unwrap_or(0),
            count: all["count"].as_u64().unwrap_or(0),
            days: list("days")
                .iter()
                .filter_map(|d| Some(Day { number: d["day"].as_i64()?, updated: d["updated"].as_u64()?, failed: d["failed"].as_u64()? }))
                .collect(),
            tools: list("tools").iter().filter_map(|t| t.as_str().map(str::to_string)).collect(),
            path: all["path"].as_str().unwrap_or_default().to_string(),
            settings: all["settings"]
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                .collect(),
        }
    }

    pub fn save(&self, p: &Past) -> io::Result<()> {
        let days: Vec<Value> = p.days.iter().map(|d| json!({"day": d.number, "updated": d.updated, "failed": d.failed})).collect();
        let all = json!({"when": p.when, "full": p.full, "count": p.count, "days": days, "tools": p.tools, "path": p.path, "settings": p.settings.iter().map(|(k, v)| (k.clone(), json!(v))).collect::<serde_json::Map<_, _>>(), "skills": p.raw_rows()});
        sys::write_whole(&self.file(), &all.to_string())
    }

    pub fn lock(&self) -> io::Result<Option<fs::File>> {
        sys::lock(&self.dir.join("lock"))
    }

    pub fn begin(&self) -> io::Result<()> {
        let me = std::process::id().cast_signed();
        fs::write(self.running(), format!("{me} {}", sys::began(me).unwrap_or(0)))
    }

    pub fn end(&self) {
        let _ = fs::remove_file(self.running());
    }

    /// Puts back what an earlier run left behind, when none is busy now. So a new terminal is enough, and nobody has to
    /// wait for the next run.
    pub fn look(&self) -> Option<Left> {
        let note = fs::read_to_string(self.running()).ok();
        if note.is_none() && !any_open(&self.dir) {
            return None;
        }
        let (cut_off, note) = (note.is_some(), note.unwrap_or_default());
        let lives = note
            .split_once(' ')
            .is_some_and(|(pid, then)| pid.parse().ok().and_then(sys::began).is_some_and(|began| began.to_string() == then));
        // A tool that was just being started when its run was killed holds the lock until it has noted its number.
        let tries = if lives { 1 } else { 400 };
        for _ in 0..tries {
            if let Ok(Some(_lock)) = self.lock() {
                return Some(Left { cut_off, stuck: recover(&self.dir) });
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        None
    }
}
