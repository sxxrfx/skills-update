//! Updates the plugins and skills of every coding agent on this computer, and says on one screen what changed and what
//! failed.
mod answer;
mod ask;
mod board;
mod daily;
mod keep;
mod run;
mod state;
mod sys;
mod tools;
mod why;

use answer::{About, Paint};
use serde_json::json;
use state::{Left, Past, Row, Run, Store};
use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

const VERBS: [&str; 7] = ["last", "all", "show", "daily", "nudge", "state", "help"];
const FINE: u8 = 0;
const FAILED: u8 = 1;
const WRONG: u8 = 2;
const STOPPED: u8 = 130;

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // After `--` everything is the name of a skill, also when a command has the same name.
    let names = args.iter().position(|a| a == "--").map(|i| args.split_off(i)[1..].to_vec());
    let json = args.iter().any(|a| a == "--json");
    args.retain(|a| a != "--json");
    let Some(home) = std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from) else {
        eprintln!("HOME is not set, so there is no place to look for skills.");
        return ExitCode::from(WRONG);
    };
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let verb = args.first().copied().unwrap_or_default();
    if matches!(verb, "help" | "-h" | "--help") {
        let p = paint();
        say(&if json { pretty(&answer::help_json()) } else { answer::help(p) });
        return ExitCode::from(FINE);
    }
    if matches!(verb, "--version" | "-V") {
        say(concat!("skills-update ", env!("CARGO_PKG_VERSION"), "\n"));
        return ExitCode::from(FINE);
    }
    let store = match Store::open(&home) {
        Ok(store) => store,
        Err(e) => {
            eprintln!("Nothing was updated. The folder for its notes could not be made: {e}.");
            return ExitCode::from(FAILED);
        }
    };
    let left = if verb == "--daily" { None } else { store.look() };
    let app = App { past: store.load(), daily: daily::read(&home), now: sys::now(), left, home, store, json, paint: paint() };
    if verb == "--daily" {
        app.past.use_settings();
    }
    ExitCode::from(match (names, args.as_slice()) {
        (Some(names), []) => app.update(&names, false),
        (Some(names), ["show"]) if names.len() == 1 => app.show(&names[0]),
        (Some(_), _) => app.wrong("Only names of skills can come after --."),
        (None, ["--daily"]) => app.update(&[], true),
        (None, ["last"]) => app.last(),
        (None, ["state"]) => App { json: true, ..app }.last(),
        (None, ["all"]) => app.all(),
        (None, ["show", name]) => app.show(name),
        (None, ["show", ..]) => app.wrong("Which one? For example skills-update show sql-coach."),
        (None, ["nudge"]) => app.nudge(),
        (None, ["daily"]) => app.daily(None),
        (None, ["daily", what]) => app.daily(Some(what)),
        (None, [verb, ..]) if VERBS.contains(verb) => app.wrong(&format!("{verb} stands alone. skills-update help lists every command.")),
        (None, names) => match names.iter().find(|n| n.starts_with('-')) {
            Some(flag) => app.wrong(&format!("There is no {flag}. skills-update help lists every command.")),
            None => app.update(&names.iter().map(ToString::to_string).collect::<Vec<_>>(), false),
        },
    })
}

fn paint() -> Paint {
    Paint::new(std::io::stdout().is_terminal(), sys::terminal_width(), |key| std::env::var(key).ok())
}

/// Prints, and does not mind when nobody reads to the end.
fn say(text: &str) {
    let _ = std::io::stdout().write_all(text.as_bytes());
}

fn pretty(v: &serde_json::Value) -> String {
    format!("{v:#}\n")
}

struct App {
    home: PathBuf,
    store: Store,
    past: Past,
    daily: Option<daily::Daily>,
    now: i64,
    left: Option<Left>,
    json: bool,
    paint: Paint,
}

impl App {
    fn about(&self) -> About {
        let missed = daily::missed(self.daily.as_ref(), self.past.full, self.now);
        About {
            paint: self.paint,
            now: self.now,
            daily: self.daily.as_ref().map(|d| d.at),
            named: false,
            fresh: false,
            missed,
            left: None,
            unknown: vec![],
            agents: vec![],
        }
    }

    fn wrong(&self, text: &str) -> u8 {
        if self.json {
            say(&pretty(&json!({"error": text})));
        }
        eprint!("{}", answer::trouble(self.paint, text));
        WRONG
    }

    /// Prints the answer in the form that was asked for, what needs the person first, and says whether anything failed.
    fn answer(&self, past: &Past, rows: &[&Row], about: &About) -> u8 {
        let (needy, others): (Vec<&Row>, Vec<&Row>) = rows.iter().partition(|r| r.needs_you());
        let rows = &[needy, others].concat()[..];
        say(&if self.json { pretty(&answer::answer_json(rows, past.when, about)) } else { answer::answer(rows, about) });
        let stuck = about.left.as_ref().is_some_and(|l| !l.stuck.is_empty());
        if stuck || rows.iter().any(|r| matches!(r.state, board::State::Failed(_))) { FAILED } else { FINE }
    }

    /// The agents on this computer, for when none of them has a skill.
    fn agents(&self) -> Vec<&'static str> {
        let asker = run::asker(&self.store, &self.home, &self.past);
        tools::AGENTS.iter().filter(|(_, tool)| asker.find(tool).is_some()).map(|(name, _)| *name).collect()
    }

    fn last(&self) -> u8 {
        let about = About { left: self.left.clone(), agents: self.agents(), ..self.about() };
        if self.past.when == 0 && !self.json {
            say(&about.left.as_ref().map_or_else(|| "It has not run yet. skills-update\n".into(), |left| answer::left(self.paint, left)));
            return u8::from(about.left.is_some_and(|l| !l.stuck.is_empty()));
        }
        let code = self.answer(&self.past, &self.past.rows.iter().collect::<Vec<_>>(), &about);
        if self.paint.width.is_some() && !self.json {
            self.seen();
        }
        code
    }

    /// Notes that the person has seen the news. If a run is busy it will note its own, so nothing is written then.
    fn seen(&self) {
        if let Ok(Some(_lock)) = self.store.lock() {
            let mut past = self.store.load();
            if past.rows.iter().any(|r| !r.seen) {
                past.rows.iter_mut().for_each(|r| r.seen = true);
                let _ = self.store.save(&past);
            }
        }
    }

    fn all(&self) -> u8 {
        let about = About { agents: self.agents(), ..self.about() };
        say(&if self.json {
            pretty(&self.past.rows.iter().map(|r| answer::row_json(r, false)).collect())
        } else {
            answer::all(&self.past.rows, &about)
        });
        FINE
    }

    /// The skills a person means: the exact name, also without the marketplace, or the only one that starts like it.
    fn meant(&self, name: &str) -> Vec<&Row> {
        let exact: Vec<&Row> = self.past.rows.iter().filter(|r| r.name == name || r.name.split(['@', ':']).next() == Some(name)).collect();
        let near: Vec<&Row> = self.past.rows.iter().filter(|r| r.name.starts_with(name)).collect();
        if !exact.is_empty() || near.iter().any(|r| r.name != near[0].name) { exact } else { near }
    }

    fn unknown(&self, name: &str) -> u8 {
        let known = self.past.rows.iter().map(|r| r.name.as_str()).chain(VERBS);
        let near =
            known.map(|k| (steps_between(name, k), k)).min().filter(|(far, _)| (1..=2).contains(far) && far * 2 <= name.chars().count());
        self.wrong(&near.map_or_else(
            || format!("No skill is called {name}. skills-update all lists them."),
            |(_, k)| format!("No skill is called {name}. Did you mean skills-update {k}?"),
        ))
    }

    fn show(&self, name: &str) -> u8 {
        let rows = self.meant(name);
        if rows.is_empty() {
            return self.unknown(name);
        }
        let about = self.about();
        say(&if self.json {
            pretty(&rows.iter().map(|r| answer::row_json(r, true)).collect())
        } else {
            rows.iter().map(|r| answer::show(r, &about)).collect::<Vec<_>>().join("\n")
        });
        FINE
    }

    fn nudge(&self) -> u8 {
        let about = self.about();
        if self.json {
            let needy: Vec<_> = self.past.rows.iter().filter(|r| r.needs_you()).map(|r| answer::row_json(r, false)).collect();
            say(&pretty(
                &json!({"needsYou": needy, "notPutBack": self.left.as_ref().map_or(json!([]), answer::stuck_json), "dailyStopped": about.missed.map(|(days, why)| json!({"days": days, "why": why}))}),
            ));
        } else if let Some(one) = self.left.as_ref().and_then(|l| l.stuck.first()) {
            say(&answer::nudge_stuck(self.paint, &one.name));
        } else {
            say(&answer::nudge(&self.past, &about));
        }
        FINE
    }

    fn daily(self, what: Option<&str>) -> u8 {
        let asker = run::asker(&self.store, &self.home, &self.past);
        if what == Some("off") {
            if let Err(e) = daily::off(&asker, &self.home) {
                return self.trouble(&format!("The daily run could not be switched off: {e}."));
            }
            say(&if self.json {
                pretty(&daily::to_json(None, daily::older(&asker, &self.home).as_deref()))
            } else {
                "Off. It runs only when you ask.\n".into()
            });
            return FINE;
        }
        let at = match what {
            Some(text) => match daily::time(text) {
                Some(at) => at,
                None => return self.wrong(&format!("{text} is not a time. For half past eight: skills-update daily 08:30")),
            },
            None => self.daily.as_ref().map_or((10, 0), |d| d.at),
        };
        let older = daily::older(&asker, &self.home);
        // Asking to see it changes nothing. In a program, `daily --json` only ever looks.
        let change = what.is_some() || (self.daily.is_none() && !self.json);
        if change {
            if let Some(command) = &older {
                return self.trouble(&format!("The older version of this program still runs every day, and both would update the same skills. Switch it off first:\n\n  {command}"));
            }
            if !daily::has_launchd(&asker) {
                return match daily::cron_line(at) {
                    Ok(line) => self.trouble(&format!("This system has no launchd. Add this line with crontab -e:\n\n  {line}")),
                    Err(e) => self.trouble(&e.to_string()),
                };
            }
            if let Err(e) = daily::on(&asker, &self.store, &self.home, at) {
                return self.trouble(&format!("The daily run could not be switched on: {e}."));
            }
        }
        // The daily run has no terminal to learn from where the tools are, so it is written down now.
        if change && let Ok(Some(_lock)) = self.store.lock() {
            let mut past = self.store.load();
            past.learn();
            let _ = self.store.save(&past);
        }
        let daily = daily::read(&self.home);
        if self.json {
            say(&pretty(&daily::to_json(daily.as_ref(), older.as_deref())));
        } else {
            say(&answer::daily(&self.past, &self.about(), at, !daily::nudges(&self.home)));
        }
        FINE
    }

    fn trouble(&self, text: &str) -> u8 {
        if self.json {
            say(&pretty(&json!({"error": text})));
        }
        eprint!("{}", answer::trouble(self.paint, text));
        FAILED
    }

    fn update(mut self, names: &[String], daily: bool) -> u8 {
        sys::listen_for_stop();
        let names: Vec<String> = names
            .iter()
            .flat_map(|n| {
                let known: Vec<String> = self.meant(n).iter().map(|r| r.name.clone()).collect();
                if known.is_empty() { vec![n.clone()] } else { known }
            })
            .collect();
        let before = self.past.count;
        let mut waited = false;
        let _lock = loop {
            match self.store.lock() {
                Ok(Some(lock)) => break lock,
                Ok(None) if !waited => {
                    waited = true;
                    eprintln!("Another update is running, so this one waits.\n");
                }
                Ok(None) if sys::stopping() => return STOPPED,
                Ok(None) => std::thread::sleep(Duration::from_millis(100)),
                Err(e) => return self.trouble(&format!("Nothing was updated. The lock could not be used: {e}.")),
            }
        };
        self.past = self.store.load();
        let mut unknown = Vec::new();
        if !(waited && names.is_empty() && self.past.count > before) {
            match self.run(&names, daily) {
                Ok(names) => unknown = names,
                Err(code) => return code,
            }
        } else if !daily {
            self.past.rows.iter_mut().for_each(|r| r.seen = true);
            let _ = self.store.save(&self.past);
        }
        if daily {
            return u8::from(self.past.rows.iter().any(|r| matches!(r.state, board::State::Failed(_))));
        }
        // What has no agent is not a skill, but something this run could not do.
        let mine: Vec<&Row> = self
            .past
            .rows
            .iter()
            .filter(|r| names.is_empty() || names.contains(&r.name) || (r.agent.is_empty() && r.at == self.past.when))
            .collect();
        if let (Some(first), true) = (unknown.first(), mine.is_empty()) {
            return self.unknown(first);
        }
        let about = About {
            named: !names.is_empty(),
            unknown: unknown.clone(),
            fresh: true,
            now: self.past.when,
            agents: if mine.is_empty() { self.agents() } else { vec![] },
            ..self.about()
        };
        let code = self.answer(&self.past, &mine, &about);
        for name in &unknown {
            eprint!("{}", answer::trouble(self.paint, &format!("No skill is called {name}.")));
        }
        if unknown.is_empty() { code } else { WRONG }
    }

    /// Does one run and remembers it. The names nobody knows, or an exit code when there is nothing more to say.
    fn run(&mut self, names: &[String], daily: bool) -> Result<Vec<String>, u8> {
        let asker = run::asker(&self.store, &self.home, &self.past);
        let tools = run::tools_here(&asker);
        if let Err(e) = self.store.begin() {
            return Err(self.trouble(&format!("Nothing was updated. Its notes could not be written: {e}.")));
        }
        let live = !daily && std::io::stderr().is_terminal();
        let draw = live.then(|| Paint::new(true, None, |key| std::env::var(key).ok()));
        let items = run::update(asker, &self.past, names, draw);
        let (n, m) = (items.iter().filter(|i| i.state != board::State::NotTried).count(), items.len());
        // A name can also be on a list that could not be read.
        let unknown = names.iter().filter(|name| !items.iter().any(|i| i.name == **name || i.kind == "list")).cloned().collect();
        self.past.add(&Run { items, named: !names.is_empty(), daily, now: sys::now() });
        if !daily {
            self.past.learn();
        }
        if names.is_empty() && !sys::stopping() {
            self.past.tools = tools;
        }
        if let Err(e) = self.store.save(&self.past) {
            eprintln!("This run could not be remembered: {e}.");
        }
        self.store.end();
        if sys::stopping() {
            self.trouble(&format!("Stopped. {n} of {m} were checked. The others are as they were."));
            return Err(STOPPED);
        }
        Ok(unknown)
    }
}

/// How many letters have to change to make one word the other.
fn steps_between(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let next = (corner + usize::from(x != *y)).min(row[j] + 1).min(row[j + 1] + 1);
            corner = std::mem::replace(&mut row[j + 1], next);
        }
    }
    row[b.len()]
}
