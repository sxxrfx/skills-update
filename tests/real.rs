//! What only the finished program can show: real processes that are killed, that hang and that live on, two runs at
//! once, Ctrl-C and a real terminal. One test for each kind of thing that can go wrong. That it holds at every moment
//! is shown in one process, in tests/core. Nothing here touches the real home or the network.
use serde_json::Value;
use stand_ins::{
    Host,
    real::{Real, git_program},
};
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

#[allow(dead_code, reason = "playing the tools is for examples/stand_in.rs")]
mod stand_ins;

/// Longer than this is never needed, whatever else the computer is doing.
const LONGEST: Duration = Duration::from_secs(40);
const EACH: [(&str, &str); 6] = [
    ("claude", "data/sql-coach"),
    ("codex", "shell-safety"),
    ("gemini", "map-maker"),
    ("clone", ".codex/skills/tidy-tests"),
    ("gh", ".claude/skills/colour-check"),
    ("skills", "type-hints"),
];
/// The command of each tool that writes, and with which of its steps it is in the middle of that.
const WRITES: [&str; 5] = ["claude plugin update", "codex plugin marketplace upgrade", "gemini", "gh skill update", "pnpm"];

struct World(PathBuf);

impl World {
    /// One skill of every kind, each with a new version waiting.
    fn new() -> World {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let name = format!("skills-update-real-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
        let w = World(fs::canonicalize(std::env::temp_dir()).unwrap().join(name));
        let program = Path::new(env!("CARGO_BIN_EXE_skills-update")).with_file_name("examples").join("stand_in");
        assert!(program.exists(), "the stand-ins are not built: cargo build --profile test --example stand_in");
        stand_ins::make(&Real, &w.0, "empty", &program);
        EACH.iter().for_each(|(kind, name)| stand_ins::add(&Real, &w.0, kind, name, "1.0.0", "2.0.0"));
        w
    }

    /// The same thing goes wrong in every tool that writes.
    fn all_tools(action: &str) -> World {
        let w = World::new();
        fs::write(w.0.join("world/rules"), WRITES.map(|t| format!("{t} => {action}\n")).concat()).unwrap();
        w
    }

    fn calm(&self) {
        let _ = fs::remove_file(self.0.join("world/rules"));
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_skills-update"));
        c.args(args).current_dir(&self.0).env_clear().env("HOME", self.0.join("home")).env("STAND_IN", self.0.join("world"));
        c.env("SKILLS_UPDATE_PATH", self.0.join("bin")).env("PATH", "/usr/bin:/bin").env("GIT_CONFIG_GLOBAL", "/dev/null");
        c.env("TMPDIR", std::env::temp_dir()).env("STAND_IN_GIT", git_program());
        // Which fault is switched on in the copy that tests/planted makes.
        c.envs(std::env::var_os("PLANTED").map(|name| ("PLANTED", name)));
        c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        c
    }

    fn run(&self, args: &[&str]) -> Output {
        finish(self.command(args).spawn().unwrap())
    }

    fn calls(&self, start: &str) -> usize {
        Real.read(&self.0.join("world/calls")).unwrap_or_default().lines().filter(|l| l.starts_with(start)).count()
    }

    /// The version of each skill on the disk, or BROKEN, by a judge that shares no code with the program.
    fn disk(&self) -> BTreeMap<String, String> {
        serde_json::from_value(stand_ins::check(&Real, &self.0)).unwrap()
    }

    #[track_caller]
    fn all_whole(&self, note: &str) {
        let disk = self.disk();
        assert!(disk.len() == EACH.len() && disk.values().all(|v| !v.starts_with("BROKEN")), "{note}: {disk:?}");
    }

    /// One look puts everything back, whoever still lives, and one quiet run then brings the newest of everything.
    #[track_caller]
    fn comes_right(&self) {
        self.calm();
        let last = text(&self.run(&["last"]).stdout);
        let first = self.disk();
        self.all_whole(&format!("at the first look: {last}"));
        // Whoever still wrote would show within a few of their steps.
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(first, self.disk(), "a tool of the killed run still writes");
        let said = self.run(&["--json"]);
        assert_eq!(said.status.code(), Some(0), "{}{}", text(&said.stdout), text(&said.stderr));
        self.all_new();
    }

    #[track_caller]
    fn all_new(&self) {
        let disk = self.disk();
        assert!(disk.len() == EACH.len() && disk.values().all(|v| v == "2.0.0"), "{disk:?}");
        let state = self.0.join("home/.local/state/skills-update");
        assert_eq!((Real.list(&state.join("open")), Real.there(&state.join("running"))), (vec![], false));
    }

    #[track_caller]
    fn until(&self, what: &str, happened: impl Fn() -> bool) {
        let began = Instant::now();
        while !happened() {
            assert!(began.elapsed() < LONGEST, "waited too long for {what}: {:?}", self.disk());
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn json(said: &Output) -> Value {
    serde_json::from_slice(&said.stdout).unwrap_or_else(|e| panic!("{e}: {}{}", text(&said.stdout), text(&said.stderr)))
}

fn names(said: &Output, list: &str) -> Vec<String> {
    let mut all: Vec<String> = json(said)[list].as_array().unwrap().iter().map(|r| r["name"].as_str().unwrap().into()).collect();
    all.sort();
    all
}

/// Waits for the end of a program, and ends it when that takes too long.
#[track_caller]
fn finish(child: Child) -> Output {
    let pid = i32::try_from(child.id()).unwrap();
    let (tell, told) = channel();
    std::thread::spawn(move || tell.send(child.wait_with_output()));
    told.recv_timeout(LONGEST).map_or_else(
        |_| {
            send(pid, libc::SIGKILL);
            panic!("the program did not end")
        },
        Result::unwrap,
    )
}

fn send(pid: i32, signal: i32) {
    // SAFETY: a plain call without pointers.
    unsafe { libc::kill(pid, signal) };
}

#[test]
fn a_usual_day() {
    let w = World::new();
    let said = w.run(&["--json"]);
    assert_eq!((said.status.code(), names(&said, "updated").len()), (Some(0), 6), "{}", text(&said.stdout));
    w.all_new();
    let show = text(&w.run(&["show", "tidy-tests"]).stdout);
    assert!(show.contains("-Version 1.0.0") && show.contains("+Version 2.0.0"), "{show}");
    let again = json(&w.run(&["--json"]));
    assert_eq!((&again["unchanged"], &again["failed"]), (&Value::from(6), &Value::Array(vec![])), "{again}");
}

#[test]
fn every_tool_dies_in_the_middle() {
    let w = World::all_tools("die-at 3");
    let said = w.run(&["--json"]);
    assert_eq!((said.status.code(), names(&said, "updated")), (Some(1), vec!["tidy-tests".to_string()]), "{}", text(&said.stdout));
    assert_eq!(names(&said, "failed").len(), 5, "{}", text(&said.stdout));
    w.all_whole("every tool died");
    w.comes_right();
}

/// Each has a helper that goes on writing, and one does not want to stop when it is asked to.
#[test]
fn every_tool_hangs() {
    let w = World::all_tools("child; hang-at 3");
    let rules = Real.read(&w.0.join("world/rules")).unwrap().replace("gemini =>", "gemini => stubborn;");
    fs::write(w.0.join("world/rules"), rules).unwrap();
    let said = finish(w.command(&["--json"]).env("SKILLS_UPDATE_LIMIT", "1").spawn().unwrap());
    assert_eq!((said.status.code(), names(&said, "updated")), (Some(1), vec!["tidy-tests".to_string()]), "{}", text(&said.stdout));
    assert_eq!(text(&said.stdout).matches("did not answer in time").count(), 5, "{}", text(&said.stdout));
    w.all_whole("every tool hung");
    w.comes_right();
}

/// The first tool that is in the middle of writing kills the program, and all of them go on without it.
#[test]
fn the_program_dies_and_its_tools_live_on() {
    let w = World::all_tools("parent-at 3; each 20");
    let said = w.run(&[]);
    assert_eq!(said.status.signal(), Some(libc::SIGKILL), "{}", text(&said.stdout));
    w.comes_right();
}

#[test]
fn the_program_dies_together_with_a_tool() {
    let w = World::all_tools("both-at 4; each 5");
    assert_eq!(w.run(&[]).status.signal(), Some(libc::SIGKILL));
    w.comes_right();
}

/// The daily run and three by hand. They wait, and show what the first has done.
#[test]
fn four_runs_at_once() {
    let w = World::all_tools("each 5");
    let daily = w.command(&["--daily"]).spawn().unwrap();
    w.until("the first run", || w.calls("claude plugin list") > 0);
    let by_hand = [(); 3].map(|()| w.command(&["--json"]).spawn().unwrap()).map(finish);
    assert_eq!(finish(daily).status.code(), Some(0));
    for said in by_hand {
        assert!(text(&said.stderr).contains("Another update is running"), "{}", text(&said.stderr));
        assert_eq!((said.status.code(), names(&said, "updated").len()), (Some(0), 6), "{}", text(&said.stdout));
    }
    assert_eq!(w.calls("claude plugin list"), 1, "more than one of them did the work");
    w.all_new();
}

/// The first is killed while the second waits for it, so the second does all the work.
#[test]
fn the_second_run_takes_over_when_the_first_dies() {
    let w = World::all_tools("hang-at 4");
    let first = w.command(&["--daily"]).spawn().unwrap();
    w.until("a tool in the middle", || w.disk().values().any(|v| v.starts_with("BROKEN")));
    let mut second = w.command(&["--json"]).spawn().unwrap();
    let mut told = [0; 25];
    second.stderr.as_mut().unwrap().read_exact(&mut told).unwrap();
    assert_eq!(text(&told), "Another update is running");
    w.calm();
    send(first.id().cast_signed(), libc::SIGKILL);
    finish(first);
    assert_eq!(finish(second).status.code(), Some(0));
    w.all_new();
}

#[test]
fn a_person_stops_it() {
    let w = World::all_tools("each 0");
    fs::write(w.0.join("world/rules"), "gemini => hang-at 4\n").unwrap();
    let run = w.command(&[]).spawn().unwrap();
    w.until("five skills", || {
        w.disk().iter().all(|(name, v)| if name == "map-maker" { v.starts_with("BROKEN") } else { v == "2.0.0" })
            && Real.list(&w.0.join("home/.local/state/skills-update/open")).len() == 1
    });
    send(run.id().cast_signed(), libc::SIGINT);
    let said = finish(run);
    assert!(said.status.code() == Some(130) && text(&said.stderr).contains("Stopped. 5 of 6 were checked."), "{}", text(&said.stderr));
    w.all_whole("stopped");
    w.comes_right();
}

#[test]
fn the_daily_run_is_switched_on_and_off() {
    let w = World::new();
    let plist = w.0.join("home/Library/LaunchAgents/local.skills-update.daily.plist");
    let on = w.run(&["daily", "8:30", "--json"]);
    assert_eq!(json(&on)["at"], "08:30");
    let job = Real.read(&plist).unwrap();
    assert!(job.contains(env!("CARGO_BIN_EXE_skills-update")) && !job.contains("node"), "{job}");
    assert_eq!((w.run(&["daily", "off"]).status.code(), Real.there(&plist)), (Some(0), false));
    // launchd says no once, because it has not let go of the old one yet.
    assert_eq!([w.calls("launchctl bootstrap"), w.calls("launchctl bootout")], [2, 2]);
}

/// Runs it in a terminal of this width, and gives everything that appears there.
fn in_a_terminal(mut command: Command, width: u16) -> String {
    let size = libc::winsize { ws_row: 40, ws_col: width, ws_xpixel: 0, ws_ypixel: 0 };
    let (mut ours, mut theirs) = (0, 0);
    let null = std::ptr::null_mut();
    // SAFETY: both numbers and the size outlive the call, and the other two may be null.
    assert_eq!(unsafe { libc::openpty(&raw mut ours, &raw mut theirs, null, null.cast(), (&raw const size).cast_mut()) }, 0);
    // SAFETY: the call above has opened both, and nobody else has them.
    let (mut ours, theirs) = unsafe { (fs::File::from_raw_fd(ours), OwnedFd::from_raw_fd(theirs)) };
    assert!(theirs.as_raw_fd() > 2);
    let child = command.stdin(theirs.try_clone().unwrap()).stdout(theirs.try_clone().unwrap()).stderr(theirs).spawn().unwrap();
    drop(command);
    let (mut all, mut some) = (Vec::new(), [0; 4096]);
    // Some systems end it with an error once nobody else has it open.
    while let Ok(n @ 1..) = ours.read(&mut some) {
        all.extend(&some[..n]);
    }
    finish(child);
    text(&all)
}

#[test]
fn a_terminal_has_colours_and_a_pipe_has_none() {
    let w = World::new();
    let piped = text(&w.run(&[]).stdout);
    assert!(piped.contains("sql-coach") && !piped.contains('\u{1b}'), "{piped:?}");
    let shown = in_a_terminal(w.command(&["last"]), 60);
    assert!(shown.contains("sql-coach") && shown.contains("\u{1b}["), "{shown:?}");
    let mut plain = w.command(&["last"]);
    plain.env("NO_COLOR", "1");
    let plain = in_a_terminal(plain, 60);
    assert!(plain.contains("sql-coach") && !plain.contains('\u{1b}'), "{plain:?}");
}
