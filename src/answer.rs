//! What a person reads: what failed, what changed, and a count for the rest, on one screen.
use crate::board::{EDITED, State};
use crate::state::{Left, Past, Row, day, word};
use crate::sys;
use crate::why::Why;
use serde_json::{Value, json};
use std::fmt::Write;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Color {
    None,
    /// The terminal's own colors only.
    Basic,
    Few,
    Full,
}

/// How to write for whoever reads: with or without color, and how wide.
#[derive(Clone, Copy, Debug)]
pub struct Paint {
    pub color: Color,
    /// Nothing for a file or another program, where no line is cut or broken.
    pub width: Option<usize>,
}

impl Paint {
    pub fn new(tty: bool, width: Option<usize>, env: impl Fn(&str) -> Option<String>) -> Paint {
        let (term, deep) = (env("TERM").unwrap_or_default(), env("COLORTERM").unwrap_or_default());
        let color = if !tty || env("NO_COLOR").is_some_and(|v| !v.is_empty()) || term == "dumb" {
            Color::None
        } else if deep.contains("truecolor") || deep.contains("24bit") {
            Color::Full
        } else if term.contains("256") {
            Color::Few
        } else {
            Color::Basic
        };
        Paint { color, width: if tty { width } else { None } }
    }

    fn with(self, code: &str, text: &str) -> String {
        if self.color == Color::None || text.is_empty() { text.to_string() } else { format!("\x1b[{code}m{text}\x1b[0m") }
    }

    /// The one loud thing. It brings its own background, so it reads the same in a light and a dark terminal.
    pub fn plate(self, text: &str) -> String {
        match self.color {
            Color::None => text.to_string(),
            Color::Basic => self.with("1;7", &format!(" {text} ")),
            Color::Few => self.with("1;38;5;231;48;5;54", &format!(" {text} ")),
            Color::Full => self.with("1;38;2;247;242;255;48;2;43;17;102", &format!(" {text} ")),
        }
    }

    pub fn bold(self, text: &str) -> String {
        self.with("1", text)
    }

    pub fn dim(self, text: &str) -> String {
        self.with("2", text)
    }

    /// Something to type.
    pub fn command(self, text: &str) -> String {
        self.with("4", text)
    }

    /// Violet that can be seen on black and on white.
    pub fn violet(self, text: &str) -> String {
        match self.color {
            Color::Full => self.with("38;2;138;92;245", text),
            Color::Few => self.with("38;5;99", text),
            _ => text.to_string(),
        }
    }
}

/// A bar from block characters, filled up to `n` of `total`.
pub fn bar(p: Paint, n: usize, total: usize, width: usize) -> String {
    let eighths = (n * width * 8).checked_div(total).unwrap_or(0);
    let mut full = "█".repeat(eighths / 8);
    if !eighths.is_multiple_of(8) {
        full.push(['▏', '▎', '▍', '▌', '▋', '▊', '▉'][eighths % 8 - 1]);
    }
    let rest = width - full.chars().count();
    p.violet(&full) + &p.dim(&"░".repeat(rest))
}

/// What the answer has to know besides the skills.
pub struct About {
    pub paint: Paint,
    pub now: i64,
    /// When the daily run is, if it is on.
    pub daily: Option<(u32, u32)>,
    /// Only skills that were asked for.
    pub named: bool,
    /// This is a run that just ended, so its time need not be said.
    pub fresh: bool,
    /// The daily run is on and has not run for this many days, and why.
    pub missed: Option<(i64, &'static str)>,
    /// What an earlier run left behind.
    pub left: Option<Left>,
    /// Names that nobody knows.
    pub unknown: Vec<String>,
    pub agents: Vec<&'static str>,
}

fn many(n: usize, one: &str, more: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { more })
}

/// Names in a sentence: a, b and c.
fn words(list: &[&str]) -> String {
    match list {
        [] => String::new(),
        [one] => (*one).to_string(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

pub fn clock((h, m): (u32, u32)) -> String {
    format!("{h:02}:{m:02}")
}

/// "today at 10:00"
pub fn when(at: i64, now: i64) -> String {
    const MONTHS: [&str; 12] =
        ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let tm = sys::local(at);
    let date = match day(now) - day(at) {
        0 => "today".to_string(),
        1 => "yesterday".to_string(),
        _ => format!("on {} {}", tm.tm_mday, MONTHS[usize::try_from(tm.tm_mon).unwrap_or(0) % 12]),
    };
    format!("{date} at {:02}:{:02}", tm.tm_hour, tm.tm_min)
}

/// How many columns a terminal uses for a letter.
fn columns(c: char) -> usize {
    match u32::from(c) {
        0x300..=0x36f | 0x200b..=0x200f | 0xfe00..=0xfe0f => 0,
        0x1100..=0x115f
        | 0x2e80..=0xa4cf
        | 0xac00..=0xd7a3
        | 0xf900..=0xfaff
        | 0xfe30..=0xfe6f
        | 0xff00..=0xff60
        | 0xffe0..=0xffe6
        | 0x1f300..=0x1f64f
        | 0x1f680..=0x1f6ff
        | 0x1f900..=0x1f9ff
        | 0x20000..=0x3fffd => 2,
        _ => 1,
    }
}

fn wide(text: &str) -> usize {
    text.chars().map(columns).sum()
}

fn cut(name: &str, most: usize) -> String {
    if wide(name) <= most {
        return name.to_string();
    }
    let mut room = most.saturating_sub(1);
    name.chars().take_while(|c| room.checked_sub(columns(*c)).map(|left| room = left).is_some()).chain(['…']).collect()
}

fn pad(text: &str, width: usize) -> String {
    text.to_string() + &" ".repeat(width.saturating_sub(wide(text)))
}

/// A line of words that never breaks a command in two, and goes on under its own start.
struct Flow {
    text: String,
    at: usize,
    indent: usize,
    width: usize,
}

impl Flow {
    fn new(start: &str, seen: usize, indent: usize, p: Paint) -> Flow {
        Flow { text: start.to_string(), at: seen, indent, width: p.width.unwrap_or(usize::MAX) }
    }

    fn word(mut self, shown: &str, painted: &str) -> Flow {
        let long = wide(shown);
        if self.at > self.indent && self.at + 1 + long > self.width {
            let _ = write!(self.text, "\n{}", " ".repeat(self.indent));
            self.at = self.indent;
        } else if self.at > self.indent {
            self.text.push(' ');
            self.at += 1;
        }
        self.text.push_str(painted);
        self.at += long;
        self
    }

    fn say(self, text: &str, paint: impl Fn(&str) -> String) -> Flow {
        text.split(' ').filter(|w| !w.is_empty()).fold(self, |f, w| f.word(w, &paint(w)))
    }

    fn plain(self, text: &str) -> Flow {
        self.say(text, str::to_string)
    }

    fn end(mut self) -> String {
        self.text.push('\n');
        self.text
    }
}

fn line(p: Paint) -> Flow {
    Flow::new("", 0, 0, p)
}

/// When a failure is tried again without anyone doing anything.
fn again(a: &About) -> Option<String> {
    let at = a.daily?;
    let tm = sys::local(a.now);
    let later = (at.0.cast_signed(), at.1.cast_signed()) > (tm.tm_hour, tm.tm_min);
    Some(if later { format!("later today at {}", clock(at)) } else { "tomorrow".into() })
}

/// A failure's reason and the next step.
fn reason(f: Flow, r: &Row, why: &Why, a: &About) -> Flow {
    let p = a.paint;
    let own = if r.agent.is_empty() { "skills-update".into() } else { format!("skills-update {}", r.name) };
    let f = f.plain(&why.text);
    let f = if r.days >= 3 { f.plain(&format!("It has failed {} days in a row.", r.days)) } else { f };
    match (&why.fix, again(a)) {
        (Some(fix), _) => f.word(fix, &p.command(fix)),
        (None, _) if why.needs_you => f,
        (None, Some(when)) => f.say(&format!("Tried again {when}."), |w| p.dim(w)),
        (None, None) => f.word(&own, &p.command(&own)),
    }
}

pub fn answer(rows: &[&Row], a: &About) -> String {
    let p = a.paint;
    let mut out = String::new();
    if let Some((days, cause)) = a.missed {
        out += &(p.plate(&format!("The daily run stopped {} ago", many(usize::try_from(days).unwrap_or(0), "day", "days"))) + "\n");
        let fix = format!("skills-update daily {}", clock(a.daily.unwrap_or((10, 0))));
        out += &Flow::new("  ", 2, 2, p).plain(cause).word(&fix, &p.command(&fix)).end();
        out.push('\n');
    }
    if let Some(l) = &a.left {
        out += &(left(p, l) + "\nBefore that:\n\n");
    }
    if rows.is_empty() {
        return out + &nothing_there(a);
    }
    let of = |want: fn(&State) -> bool| rows.iter().copied().filter(|r| want(&r.state)).collect::<Vec<&Row>>();
    let (failed, updated, skipped, same, left) = (
        of(|s| matches!(s, State::Failed(_))),
        of(|s| matches!(s, State::Updated { .. })),
        of(|s| matches!(s, State::Skipped(_))),
        of(|s| *s == State::Unchanged),
        of(|s| *s == State::NotTried),
    );
    let offline = |r: &&Row| matches!(&r.state, State::Failed(why) if why.offline);
    if !failed.is_empty() && updated.is_empty() && same.is_empty() && left.is_empty() && failed.iter().all(offline) {
        out += &(p.plate("No internet, so nothing was updated") + "\n");
        let were =
            if rows.len() == 1 { "Your skill is as it was.".into() } else { format!("Your {} skills are as they were.", rows.len()) };
        let next = again(a).map_or("Try it again later.".into(), |when| format!("It is tried again {when}."));
        return out + &line(p).plain(&were).plain(&next).end();
    }
    let longest = failed.iter().chain(&updated).map(|r| wide(&r.name)).max().unwrap_or(0);
    let column = if p.width.is_some() { longest.min(33) + 3 } else { longest + 3 };
    let name = |r: &Row| pad(&cut(&r.name, column - 2), column);
    if !failed.is_empty() {
        out += &(p.plate(&format!("{} failed", failed.len())) + "\n");
        for r in &failed {
            let State::Failed(why) = &r.state else { continue };
            let narrow = p.width.is_some_and(|w| w < 72);
            let start = if narrow { format!("  {}\n    ", name(r).trim_end()) } else { format!("  {}", name(r)) };
            let indent = if narrow { 4 } else { column + 2 };
            out += &reason(Flow::new(&start, indent, indent, p), r, why, a).end();
        }
        out.push('\n');
    }
    if !updated.is_empty() {
        out += &news(&updated, a, 16_usize.saturating_sub(failed.len()).max(4), &name);
    } else if failed.is_empty() && left.is_empty() {
        let head = if a.named && skipped.is_empty() {
            format!("{} did not change", words(&rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>()))
        } else if a.named {
            "Left alone".into()
        } else {
            "Nothing new".into()
        };
        out += &(p.plate(&head) + "\n");
    }
    out += &rest(&same, &skipped, &left, a);
    if out.ends_with("\n\n") {
        out.pop();
    }
    out
}

fn news(updated: &[&Row], a: &About, room: usize, name: &dyn Fn(&Row) -> String) -> String {
    let p = a.paint;
    let at = updated[0].at;
    let once = updated.iter().all(|r| r.at / 60 == at / 60) && !(a.fresh && at == a.now);
    let mut out = p.plate(&format!("{} updated", updated.len()));
    if once {
        out += &(" ".to_string() + &p.dim(&when(at, a.now)));
    }
    out.push('\n');
    let shown = if updated.len() > room + 1 && p.width.is_some() { room } else { updated.len() };
    let versions = |r: &Row| if let State::Updated { from, to } = &r.state { (from.clone(), to.clone()) } else { Default::default() };
    let column = updated[..shown].iter().map(|r| wide(&versions(r).0)).max().unwrap_or(0).min(14);
    for r in &updated[..shown] {
        let (from, to) = versions(r);
        let _ = writeln!(out, "  {}{} {}", name(r), p.dim(&format!("{} →", pad(&cut(&from, 14), column))), cut(&to, 24));
    }
    if shown < updated.len() {
        out += &Flow::new("  ", 2, 2, p)
            .say(&format!("and {} more", updated.len() - shown), |w| p.dim(w))
            .word("skills-update all", &p.command("skills-update all"))
            .end();
    }
    let mut agents: Vec<&str> = updated.iter().map(|r| if r.agent == "Shared" { "your agents" } else { r.agent.as_str() }).collect();
    agents.sort_unstable();
    agents.dedup();
    if agents.contains(&"your agents") {
        agents = vec!["your agents"];
    }
    out.push('\n');
    out + &line(p).plain(&format!("Restart {} to use {}.", words(&agents), if updated.len() == 1 { "it" } else { "them" })).end()
}

/// The skills nothing happened to, counted.
fn rest(same: &[&Row], skipped: &[&Row], left: &[&Row], a: &About) -> String {
    let p = a.paint;
    let dim = |w: &str| p.dim(w);
    let mut out = String::new();
    if a.named {
        for r in skipped {
            let State::Skipped(why) = &r.state else { continue };
            out += &line(p).plain(&format!("{} was skipped.", r.name)).plain(why).end();
        }
    } else {
        let mut counts = Vec::new();
        if !same.is_empty() {
            counts.push(format!("{} unchanged", same.len()));
        }
        let edited = skipped.iter().filter(|r| r.state == State::Skipped(EDITED.into())).count();
        if edited > 0 {
            counts.push(format!("{edited} skipped because you edited {}", if edited == 1 { "it" } else { "them" }));
        }
        if skipped.len() > edited {
            counts.push(format!("{} skipped{}", skipped.len() - edited, if edited > 0 { " for another reason" } else { "" }));
        }
        if !counts.is_empty() {
            let f = line(p).say(&format!("{}.", counts.join(", ")), dim);
            out += &if skipped.len() > edited { f.word("skills-update all", &p.command("skills-update all")).end() } else { f.end() };
        }
    }
    if !left.is_empty() {
        out += &line(p)
            .plain(&format!("{} not checked, because the run was stopped.", left.len()))
            .word("skills-update", &p.command("skills-update"))
            .end();
    }
    if a.daily.is_none() && !a.named {
        out += &("\n".to_string()
            + &line(p).word("skills-update daily", &p.command("skills-update daily")).say("runs this every day.", dim).end());
    }
    out
}

fn nothing_there(a: &About) -> String {
    let are = if a.agents.len() == 1 { "is" } else { "are" };
    let text = match a.agents.len() {
        0 => "No agent such as Claude Code or Codex was found on this computer.".to_string(),
        n => format!(
            "{} {are} installed. {} a plugin or a skill that came from somewhere else.",
            words(&a.agents),
            ["It does not have", "Neither has", "None of them has"][n.min(3) - 1]
        ),
    };
    a.paint.plate("No skills to update") + "\n" + &line(a.paint).plain(&text).end()
}

/// Everything about one skill: what changed, or the whole error.
pub fn show(r: &Row, a: &About) -> String {
    let p = a.paint;
    let mut out = format!("{}  {}\n", p.plate(&r.name), p.dim(&r.agent));
    let dash = |v: &str| if v.is_empty() { String::new() } else { format!(", {v}") };
    let mut lines: Vec<&str> = Vec::new();
    match &r.state {
        State::Updated { from, to } => {
            out += &line(p).plain(&format!("Updated {}, {from} → {to}", when(r.at, a.now))).end();
            lines.extend(r.diff.lines());
        }
        State::Failed(why) => {
            out += &reason(line(p).say("Failed", |w| p.bold(w)), r, why, a).end();
            lines.extend(r.log.lines());
        }
        State::Skipped(why) => out += &line(p).say("Skipped", |w| p.bold(w)).plain(why).end(),
        State::Unchanged => out += &line(p).plain(&format!("Unchanged{}", dash(&r.version))).end(),
        State::NotTried => out += &line(p).plain("Not checked, because the last run was stopped.").end(),
    }
    if !lines.is_empty() {
        out.push('\n');
    }
    for l in lines {
        let l = p.width.map_or_else(|| l.to_string(), |w| cut(l, w.saturating_sub(2)));
        let shown = if l.starts_with('+') || l.starts_with("= ") {
            p.bold(l.strip_prefix("= ").unwrap_or(&l))
        } else if l.starts_with('-') {
            l
        } else {
            p.dim(&l)
        };
        let _ = writeln!(out, "  {shown}");
    }
    if matches!(r.state, State::Failed(_)) {
        let _ = writeln!(out, "\n  {}", p.command(&format!("skills-update {}", r.name)));
    }
    out
}

pub fn all(rows: &[Row], a: &About) -> String {
    let p = a.paint;
    if rows.is_empty() {
        return nothing_there(a);
    }
    let most = rows.iter().map(|r| wide(&r.name)).max().unwrap_or(0);
    let column = if p.width.is_some() { most.min(40) } else { most };
    let version = rows.iter().map(|r| wide(&r.version)).max().unwrap_or(0).min(14);
    let mut agents: Vec<&str> = rows.iter().map(|r| r.agent.as_str()).collect();
    agents.sort_unstable();
    agents.dedup();
    let mut out = String::new();
    for agent in agents {
        let _ = writeln!(out, "{}", p.plate(if agent.is_empty() { "Unknown" } else { agent }));
        for r in rows.iter().filter(|r| r.agent == agent) {
            let start = format!("  {}  {}  ", pad(&cut(&r.name, column), column), pad(&cut(&r.version, 14), version));
            let room = p.width.map_or(usize::MAX, |w| w.saturating_sub(column + version + 6));
            let state = match &r.state {
                State::Unchanged => String::new(),
                State::Skipped(why) if room > 20 => p.dim(&cut(&format!("skipped  {why}"), room)),
                State::Failed(why) if room > 20 => p.bold("failed") + "  " + &cut(&why.text, room - 8),
                State::Failed(_) => p.bold("failed"),
                other => p.dim(word(other)),
            };
            out += (start + &state).trim_end();
            out.push('\n');
        }
        out.push('\n');
    }
    out.truncate(out.trim_end().len());
    out + "\n"
}

/// Something that went wrong. Lines that are set in are commands, and stay whole so they can be copied.
pub fn trouble(p: Paint, text: &str) -> String {
    text.lines().map(|l| if l.is_empty() || l.starts_with(' ') { format!("{l}\n") } else { line(p).plain(l).end() }).collect()
}

/// What became of the things an earlier run left behind.
pub fn left(p: Paint, left: &Left) -> String {
    let head = if left.cut_off {
        "The last run was cut off"
    } else if left.stuck.is_empty() {
        "Everything is whole again"
    } else {
        "Something is not whole"
    };
    let line = |text: &str| Flow::new("  ", 2, 2, p).plain(text);
    let mut out = p.plate(head) + "\n";
    for s in &left.stuck {
        out +=
            &line(&format!("{} could not be put back: {}. Its copy is in {}.", s.name, s.why.trim_end_matches('.'), s.dir.display())).end();
    }
    if left.stuck.is_empty() {
        out += &line("What it left half done has been put back.").word("skills-update", &p.command("skills-update")).end();
    }
    out
}

pub fn stuck_json(left: &Left) -> Value {
    left.stuck.iter().map(|s| json!({"name": s.name, "why": s.why, "copy": s.dir})).collect()
}

pub fn nudge_stuck(p: Paint, name: &str) -> String {
    line(p).plain(&format!("{name} could not be put back.")).word("skills-update last", &p.command("skills-update last")).end()
}

/// What `daily` says once it is on.
pub fn daily(past: &Past, a: &About, at: (u32, u32), tell_how: bool) -> String {
    let p = a.paint;
    let mut out = p.plate(&format!("Runs every day at {}", clock(at))) + "\n";
    if !past.days.is_empty() {
        out += &history(past, a);
    }
    if tell_how {
        out += &line(p).plain("If something needs you, a new terminal can say so in one line. Add this to your ~/.zshrc:").end();
        let _ = writeln!(out, "\n  {}", p.command("skills-update nudge"));
    } else {
        out += &line(p).plain("If something needs you, your next terminal says so in one line. Otherwise it stays quiet.").end();
    }
    out.push('\n');
    out + &pair(p, "skills-update daily 08:30", "another time", 28) + &pair(p, "skills-update daily off", "only when you ask", 28)
}

/// The one line a new terminal shows, and only when something needs the person.
pub fn nudge(past: &Past, a: &About) -> String {
    let p = a.paint;
    let needy: Vec<&Row> = past.rows.iter().filter(|r| r.needs_you()).collect();
    let text = match (a.missed, needy.as_slice()) {
        (Some((days, _)), _) => format!("Your skills have not updated for {}.", many(usize::try_from(days).unwrap_or(0), "day", "days")),
        (None, []) => return String::new(),
        (None, [one]) => format!("{} could not be updated.", one.name),
        (None, more) => format!("{} skills could not be updated.", more.len()),
    };
    line(p).plain(&text).word("skills-update last", &p.command("skills-update last")).end()
}

/// Two weeks of runs as one row of blocks, higher when more was updated.
pub fn history(past: &Past, a: &About) -> String {
    let today = day(a.now);
    let of = |n: i64| past.days.iter().find(|d| d.number == n);
    let most = past.days.iter().map(|d| d.updated).max().unwrap_or(0).max(1);
    let height = |n: u64| ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'][usize::try_from(n * 7 / most).unwrap_or(0)];
    let blocks: String = (today - 13..=today).map(|n| of(n).map_or('·', |d| height(d.updated))).collect();
    let sum = |f: fn(&crate::state::Day) -> u64| usize::try_from(past.days.iter().map(f).sum::<u64>()).unwrap_or(0);
    let bad = past.days.iter().filter(|d| d.failed > 0).count();
    let failed = if bad == 0 { "nothing failed".to_string() } else { format!("something failed on {}", many(bad, "day", "days")) };
    let text = format!("14 days: {} updated, {failed}", sum(|d| d.updated));
    Flow::new(&(a.paint.violet(&blocks) + " "), 15, 0, a.paint).say(&text, |w| a.paint.dim(w)).end()
}

const HELP: [(&str, &str); 9] = [
    ("skills-update", "update everything"),
    ("skills-update NAME", "update one, or more than one"),
    ("skills-update last", "see the last run again"),
    ("skills-update show NAME", "what changed, or the whole error"),
    ("skills-update all", "every skill and its version"),
    ("skills-update daily 10:00", "run by itself every day"),
    ("skills-update daily off", "only when you ask"),
    ("skills-update nudge", "one line, and only if something needs you"),
    ("--json", "after any of these: the answer for a program"),
];

pub fn help(p: Paint) -> String {
    HELP.iter().map(|(command, what)| pair(p, command, what, 27)).collect()
}

/// A command and what it does, side by side, or below each other in a narrow window.
fn pair(p: Paint, command: &str, what: &str, column: usize) -> String {
    let (between, at) =
        if p.width.is_some_and(|w| w < column + 20) { ("\n    ".to_string(), 4) } else { (" ".repeat(column - command.len()), column) };
    Flow::new(&(p.command(command) + &between), at, at, p).say(what, |w| p.dim(w)).end()
}

pub fn help_json() -> Value {
    HELP.iter().map(|(command, what)| json!({"command": command, "does": what})).collect()
}

fn stamp(at: i64) -> Value {
    if at == 0 {
        return Value::Null;
    }
    let tm = sys::local(at);
    let off = tm.tm_gmtoff / 60;
    let sign = if off < 0 { '-' } else { '+' };
    json!(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{sign}{:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec,
        off.abs() / 60,
        off.abs() % 60
    ))
}

/// The same answer for a program.
pub fn answer_json(rows: &[&Row], at: i64, a: &About) -> Value {
    let mut out = json!({"when": stamp(at), "updated": [], "failed": [], "skipped": [], "notChecked": [], "unchanged": 0});
    for r in rows {
        let (list, row) = match &r.state {
            State::Updated { from, to } => {
                ("updated", json!({"name": r.name, "agent": r.agent, "from": from, "to": to, "when": stamp(r.at)}))
            }
            State::Failed(why) => (
                "failed",
                json!({"name": r.name, "agent": r.agent, "why": why.text, "fix": why.fix, "needsYou": r.needs_you(), "days": r.days}),
            ),
            State::Skipped(why) => ("skipped", json!({"name": r.name, "agent": r.agent, "why": why})),
            State::NotTried => ("notChecked", json!(r.name)),
            State::Unchanged => {
                out["unchanged"] = json!(out["unchanged"].as_u64().unwrap_or(0) + 1);
                continue;
            }
        };
        out[list].as_array_mut().expect("made above").push(row);
    }
    if let Some(left) = &a.left {
        out["cutOff"] = json!(left.cut_off);
        out["notPutBack"] = stuck_json(left);
    }
    if !a.unknown.is_empty() {
        out["unknown"] = json!(a.unknown);
    }
    if let Some((days, cause)) = a.missed {
        out["dailyStopped"] = json!({"days": days, "why": cause});
    }
    out
}

pub fn row_json(r: &Row, whole: bool) -> Value {
    let mut out = json!({"name": r.name, "agent": r.agent, "version": r.version, "state": word(&r.state), "when": stamp(r.at)});
    match &r.state {
        State::Updated { from, to } => (out["from"], out["to"]) = (json!(from), json!(to)),
        State::Failed(why) => {
            (out["why"], out["fix"], out["needsYou"], out["days"]) = (json!(why.text), json!(why.fix), json!(r.needs_you()), json!(r.days))
        }
        State::Skipped(why) => out["why"] = json!(why),
        _ => {}
    }
    if whole {
        (out["log"], out["diff"]) = (json!(r.log), json!(r.diff));
    }
    out
}
