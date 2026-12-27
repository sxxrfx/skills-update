//! What only real processes can show: how a tool is started, given up and ended. The tools here are lines for the shell
//! of the system, so nothing has to be built or checked first, and the program's patience is short.
use super::same::Place;
use crate::sys::{Call, End, Ended, System, mac::Mac};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const MAC: Mac = Mac { patience: [Duration::from_millis(60), Duration::from_millis(1500)] };

fn sh(place: &Place, line: &str, limit: Duration, notes: &[PathBuf]) -> std::io::Result<Ended> {
    let settings = [("MADE_UP".to_string(), "a value".to_string())];
    MAC.run(&Call { program: Path::new("/bin/sh"), args: &["-c", line], dir: &place.0, settings: &settings, scrap: &place.0, notes, limit })
}

const LONG: Duration = Duration::from_secs(20);
const SHORT: Duration = Duration::from_millis(80);

#[test]
fn a_tool_says_how_it_ended() {
    let p = Place::new();
    let done = sh(&p, "echo \"$MADE_UP $(pwd)\"; echo wrong >&2; read -r x; echo \"$x.\"; exit 3", LONG, &[]).unwrap();
    assert_eq!((done.end, done.err.as_str()), (End::Exit(3), "wrong\n"));
    assert_eq!(done.out, format!("a value {}\n.\n", p.0.display()));
    assert_eq!(sh(&p, "kill -9 $$", LONG, &[]).unwrap().end, End::Killed);
    let much = sh(
        &p,
        "i=0; while [ $i -lt 3000 ]; do echo 'a line that is long enough to fill a pipe before the end'; i=$((i+1)); done",
        LONG,
        &[],
    );
    assert_eq!(much.unwrap().out.lines().count(), 3000);
    assert!(fs::read_dir(&p.0).unwrap().next().is_none(), "it leaves its output behind");
    let missing = Call { program: Path::new("/nowhere/tool"), args: &[], dir: &p.0, settings: &[], scrap: &p.0, notes: &[], limit: LONG };
    assert!(MAC.run(&missing).is_err());
}

/// The next run finds the tool by this note, so it is there before the tool does anything at all.
#[test]
fn every_job_knows_the_tool_before_it_starts() {
    let p = Place::new();
    let notes = ["one", "two"].map(|n| p.0.join(n));
    let done = sh(&p, "cat one; echo; cat two; echo; echo $$", LONG, &notes).unwrap();
    let said: Vec<&str> = done.out.lines().collect();
    assert_eq!(said[0], said[1]);
    let (pid, began) = said[0].split_once(' ').unwrap();
    assert_eq!(pid, said[2]);
    assert!(began.parse::<u64>().unwrap() > 0);
    // One that can't even start has left its number all the same, so the number was there first.
    let early = p.0.join("early");
    let missing = Call {
        program: Path::new("/nowhere/tool"),
        args: &[],
        dir: &p.0,
        settings: &[],
        scrap: &p.0,
        notes: std::slice::from_ref(&early),
        limit: LONG,
    };
    assert!(MAC.run(&missing).is_err());
    assert!(fs::read_to_string(early).unwrap().split_once(' ').is_some_and(|(pid, _)| pid.parse::<i32>().is_ok()));
    // The time in a note is the one that a later run is told, so it knows the process again.
    let me = MAC.me();
    assert!(MAC.began(me).is_some() && MAC.began(me) == MAC.began(me));
    assert_eq!(MAC.began(pid.parse().unwrap()), None, "it still runs");
}

#[test]
fn a_tool_that_does_not_end_is_ended() {
    let p = Place::new();
    for line in ["sleep 30", "trap '' TERM; while :; do sleep 0.01; done", "(while :; do echo x >> late; sleep 0.01; done) & sleep 30"] {
        let start = Instant::now();
        assert_eq!(sh(&p, line, SHORT, &[]).unwrap().end, End::TooLong, "{line}");
        assert!(start.elapsed() < Duration::from_secs(10), "{line}");
    }
    still(&p.0.join("late"));
}

/// A tool can be done while a helper of its own still writes.
#[test]
fn a_helper_that_outlives_its_tool_is_ended() {
    let p = Place::new();
    for trap in ["", "trap '' TERM;"] {
        let line = format!("({trap} while :; do echo x >> late; sleep 0.01; done) & while ! [ -s late ]; do sleep 0.01; done");
        assert_eq!(sh(&p, &line, LONG, &[]).unwrap().end, End::Exit(0));
        still(&p.0.join("late"));
        fs::remove_file(p.0.join("late")).unwrap();
    }
}

#[track_caller]
fn still(file: &Path) {
    let before = fs::read(file).unwrap().len();
    std::thread::sleep(Duration::from_millis(60));
    assert!(before > 0 && fs::read(file).unwrap().len() == before, "something still writes");
}

/// A real `diff` for the lines that the program counts and shows.
#[test]
fn a_real_diff_is_read_like_the_made_up_one() {
    let p = Place::new();
    for (file, text) in
        [("old/a.md", "one\ntwo\n"), ("new/a.md", "one\n2\n"), ("new/b/c.md", "more\n"), ("old/same", "x\n"), ("new/same", "x\n")]
    {
        MAC.make_dirs(p.0.join(file).parent().unwrap()).unwrap();
        MAC.write(&p.0.join(file), text, None).unwrap();
    }
    let said = MAC.diff(&p.0.join("old"), &p.0.join("new"));
    let marked: Vec<&str> = said.lines().filter(|l| l.starts_with(['+', '-'])).map(|l| l.split('\t').next().unwrap()).collect();
    let name = |f: &str| p.0.join(f).display().to_string();
    let wanted = [
        format!("--- {}", name("old/a.md")),
        format!("+++ {}", name("new/a.md")),
        "-two".into(),
        "+2".into(),
        format!("--- {}", name("old/b/c.md")),
        format!("+++ {}", name("new/b/c.md")),
        "+more".into(),
    ];
    assert_eq!(marked, wanted, "{said}");
}
