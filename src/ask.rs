//! Asks another program to do something, with a time limit and without a terminal to ask questions in.
use crate::keep::Job;
pub use crate::sys::End;
use crate::sys::{Call, Kind, System};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub struct Answer {
    pub end: End,
    pub out: String,
    pub err: String,
    /// The command as a person would type it, for `show`.
    pub line: String,
}

impl Answer {
    pub fn good(&self) -> bool {
        self.end == End::Exit(0)
    }

    pub fn all(&self) -> String {
        format!("{}\n{}", self.err, self.out)
    }
}

pub struct Asker<'a> {
    pub s: &'a dyn System,
    pub home: PathBuf,
    pub path: String,
    pub state: PathBuf,
    pub limit: Duration,
    /// What a terminal has set about where the tools keep their things, for a run without one.
    pub settings: Vec<(String, String)>,
}

impl Asker<'_> {
    pub fn find(&self, tool: &str) -> Option<PathBuf> {
        let starts = |f: &PathBuf| self.s.follow(f).is_ok_and(|m| m.kind == Kind::File && m.mode & 0o111 != 0);
        std::env::split_paths(&self.path).map(|d| d.join(tool)).find(starts)
    }

    pub fn var(&self, key: &str) -> Option<String> {
        self.s.var(key).or_else(|| self.settings.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone()))
    }

    /// Runs `tool` and waits for it. Every job it may write in knows which process that is.
    pub fn ask(&self, tool: &str, args: &[&str], dir: &Path, jobs: &[&Job]) -> Answer {
        let line = format!("{tool} {}", args.join(" "));
        let ended = |end| Answer { end, out: String::new(), err: String::new(), line: line.clone() };
        if self.s.stopping() {
            return ended(End::Stopped);
        }
        let Some(program) = self.find(tool) else { return ended(End::Missing) };
        let set = |(k, v): (&str, &str)| (k.to_string(), v.to_string());
        let mut settings: Vec<(String, String)> = [
            ("PATH", self.path.as_str()),
            ("NO_COLOR", "1"),
            ("GIT_TERMINAL_PROMPT", "0"),
            ("GCM_INTERACTIVE", "never"),
            ("GIT_OPTIONAL_LOCKS", "0"),
        ]
        .map(set)
        .into();
        if self.s.var("GIT_CONFIG_COUNT").is_none() {
            // Git tidies up in the background, which would go on after git has ended.
            settings.extend(
                [
                    ("GIT_CONFIG_COUNT", "2"),
                    ("GIT_CONFIG_KEY_0", "gc.auto"),
                    ("GIT_CONFIG_VALUE_0", "0"),
                    ("GIT_CONFIG_KEY_1", "maintenance.auto"),
                    ("GIT_CONFIG_VALUE_1", "false"),
                ]
                .map(set),
            );
        }
        settings.extend(self.settings.iter().filter(|(k, _)| self.s.var(k).is_none()).cloned());
        let notes: Vec<PathBuf> = jobs.iter().map(|j| j.tool_note()).collect();
        let call = Call { program: &program, args, dir, settings: &settings, scrap: &self.state, notes: &notes, limit: self.limit };
        match self.s.run(&call) {
            Ok(done) => Answer { end: done.end, out: plain(&done.out), err: plain(&done.err), line },
            Err(e) => Answer { err: e.to_string(), ..ended(End::Stuck) },
        }
    }
}

/// Text without colors, cursor moves and lines that were drawn over.
pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                Some('[') => while chars.next().is_some_and(|c| !('@'..='~').contains(&c)) {},
                Some(']') => while chars.next().is_some_and(|c| c != '\u{7}' && c != '\u{1b}') {},
                _ => {}
            },
            '\r' if chars.peek() != Some(&'\n') => out.push('\n'),
            c if c.is_control() && c != '\n' && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}
