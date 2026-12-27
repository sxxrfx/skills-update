//! One failing, hanging or killed tool never stops the others, and never leaves a skill half updated or lost. A run is
//! filmed once, and then the program, the tool or both are killed at every single change it made to the disk.
use super::computer::{Dice, Film};
use super::stand_ins::Host;
use super::{EACH, World};
use serde_json::json;
use std::collections::HashSet;
use std::sync::{LazyLock, Mutex};

const HINTS: (&str, &str) = ("skills", "type-hints");
const COLOUR: (&str, &str) = ("gh", ".claude/skills/colour-check");
const TIDY: (&str, &str) = ("clone", ".codex/skills/tidy-tests");
const MAPS: (&str, &str) = ("gemini", "map-maker");

/// The disks from which everything came right. The same disk leads to the same run, so no test makes it again: once
/// for the first look, when nothing lives any more, and once for the quiet run after it.
static LOOKED: LazyLock<Mutex<HashSet<u64>>> = LazyLock::new(Mutex::default);
static PROVEN: LazyLock<Mutex<HashSet<u64>>> = LazyLock::new(Mutex::default);

fn is_new(all: &Mutex<HashSet<u64>>, w: &World) -> bool {
    let number = w.0.disk().number_of_all();
    all.lock().unwrap().insert(number)
}

/// After anything at all, looking at the last answer is enough to have every skill whole again, and one quiet run
/// brings every skill to its newest version.
#[track_caller]
fn comes_right(w: &World, note: &str) {
    w.calm();
    if w.0.alive().is_empty() && !is_new(&LOOKED, w) {
        return;
    }
    let last = w.run(&["last"]);
    w.all_whole(&format!("{note}, at the first look"));
    w.0.settle();
    w.all_whole(&format!("{note}, when everything has ended"));
    if !is_new(&PROVEN, w) {
        return;
    }
    let said = w.run(&["--json"]);
    assert_eq!(said.code, Some(0), "{note}: {}{}{}", last.out, said.out, said.err);
    w.all_are("2.0.0", note);
    w.nothing_left(note);
}

fn films(w: &World) -> Vec<Film> {
    let mut all = vec![w.film(&["--json"]).1];
    // The same with lanes that take turns, so that several skills are open at the same moment.
    for seed in 1..=3 {
        let w = World(w.0.again());
        w.0.mix(seed);
        all.push(w.film(&["--json"]).1);
    }
    all
}

/// Kills a run at every change, with and without the tool it was waiting for.
#[track_caller]
fn at_every_moment(w: &World, name: &str) {
    let (mut moments, mut alone) = (0, 0);
    for (i, film) in films(w).iter().enumerate() {
        for n in 0..=film.steps.len() {
            for lives in [false, true] {
                if lives && !film.busy_at(n) {
                    continue;
                }
                let w = World(film.killed_at(n, lives, (i * 10_000 + n) as u64));
                comes_right(&w, &format!("{name}, order {i}, tool lives: {lives}, {}", film.about(n)));
                moments += 1;
                alone += usize::from(lives);
            }
        }
    }
    println!("{moments} moments: {name} ({alone} of them with a tool that goes on)");
}

#[test]
fn a_run_is_killed_at_any_moment() {
    at_every_moment(&World::one_of_each(), "one skill of every kind");
}

/// Folders on another disk cannot trade places with a copy on this one, so their copies are beside them.
#[test]
fn a_run_is_killed_with_skills_on_other_disks() {
    let w = World::one_of_each();
    for dir in [".claude", ".codex", ".gemini", ".agents"] {
        w.far(&format!("home/{dir}"));
    }
    at_every_moment(&w, "every agent on a disk of its own");
}

/// A tool may throw away half of a write-protected folder before it is refused, and such a folder can't be moved.
#[test]
fn a_run_is_killed_with_write_protected_skills() {
    fn each(w: &World, dir: &str, mode: u32) {
        for name in w.0.hand().list(&w.at(dir)) {
            let place = format!("{dir}/{name}");
            if w.there(&format!("{place}/guide")) {
                w.mode(&place, mode);
            }
            if name != ".git" && w.0.hand().is_dir(&w.at(&place)) && !w.is_link(&place) {
                each(w, &place, mode);
            }
        }
    }
    let w = World::one_of_each();
    each(&w, "home", 0o555);
    let mut moments = 0;
    for (i, film) in films(&w).iter().take(2).enumerate() {
        for n in 0..=film.steps.len() {
            let lives = film.busy_at(n) && n % 2 == 0;
            let w = World(film.killed_at(n, lives, (i * 10_000 + n) as u64));
            let note = format!("order {i}, tool lives: {lives}, {}", film.about(n));
            let last = w.run(&["last"]);
            w.all_whole(&format!("{note}, at the first look: {}", last.out));
            w.0.settle();
            each(&w, "home", 0o755);
            comes_right(&w, &note);
            moments += 1;
        }
    }
    println!("{moments} moments: write-protected skills");
}

/// One command updates several skills, each with copies of its own. It has to end before the first of them is put back.
#[test]
fn a_run_is_killed_with_several_skills_of_one_tool() {
    let names = ["colour-check", "error-words", "map-maker", "next.js", "page-speed"];
    let w = World::with(&names.map(|n| ("skills", n)), "1.0.0", "2.0.0");
    for n in ["at-first", "between", "in-the-end"] {
        w.add("gh", &format!(".cursor/skills/{n}"), "1.0.0", "2.0.0");
    }
    // Each skill of `npx skills` has a job of its own, and all of them have to know the tool. Those of gh share one.
    let film = w.film(&["--json"]).1;
    assert_eq!(film.ran.iter().filter(|r| r.line.starts_with("pnpm")).map(|r| r.notes).max(), Some(names.len()));
    at_every_moment(&w, "eight skills of two tools");
}

/// Who looks after a kill reads that the run was cut off, in words and as JSON.
#[test]
fn a_run_that_was_cut_off_is_called_that() {
    let film = World::one_of_each().film(&["--json"]).1;
    let tool = film.ran.iter().find(|r| r.line.starts_with("pnpm")).unwrap();
    let cut = |args: &[&str]| World(film.killed_at(tool.to - 1, false, 1)).run(args);
    assert!(cut(&["last"]).out.contains("The last run was cut off"));
    assert_eq!(cut(&["last", "--json"]).json()["cutOff"], true);
}

/// The skills program replaces the folders of other agents by links to its own. Each of them has to survive it.
#[test]
fn a_run_is_killed_with_a_skill_in_two_folders() {
    let w = World::with(&[HINTS], "1.0.0", "2.0.0");
    w.copy("home/.agents/skills/type-hints", "home/.claude/skills/type-hints");
    for film in films(&w) {
        for n in 0..=film.steps.len() {
            let w = World(film.killed_at(n, n % 2 == 0, n as u64));
            w.run(&["last"]);
            w.0.settle();
            let versions = [".claude", ".agents"].map(|d| {
                let text = w.read(&format!("home/{d}/skills/type-hints/SKILL.md")).unwrap_or_default();
                if text.contains("Version 1.0.0") {
                    "old"
                } else if text.contains("Version 2.0.0") {
                    "new"
                } else {
                    "lost"
                }
            });
            assert!(versions == ["old"; 2] || versions == ["new"; 2], "{versions:?}: {}", film.about(n));
            comes_right(&w, &film.about(n));
        }
    }
}

/// A clone and a skill of gh are updated as a copy, so there is no moment at all with half of one.
#[test]
fn what_is_updated_as_a_copy_is_whole_at_every_moment() {
    for (i, film) in films(&World::one_of_each()).iter().enumerate() {
        for n in 0..=film.steps.len() {
            let disk = World(film.killed_at(n, false, 0)).disk();
            for name in ["tidy-tests", "colour-check"] {
                let state = &disk[name];
                assert!(
                    !state.contains("half") && !state.contains("missing") && !state.contains("git"),
                    "{name}, order {i}, {}: {state}",
                    film.about(n)
                );
            }
        }
    }
}

/// Putting things back can be cut off too, as often as it likes.
#[test]
fn the_repair_is_killed_as_well() {
    let mut dice = Dice(11);
    for film in films(&World::one_of_each()) {
        for n in (0..film.steps.len()).filter(|n| film.busy_at(*n)) {
            let mut w = World(film.killed_at(n, true, n as u64));
            let mut note = film.about(n);
            for _ in 0..3 {
                let args: &[&str] = if dice.roll(3) == 0 { &["--json"] } else { &["last"] };
                let (_, again) = w.film(args);
                let m = dice.roll(again.steps.len() + 1);
                w = World(again.killed_at(m, true, m as u64));
                note += &format!("; then {args:?}, {}", again.about(m));
            }
            comes_right(&w, &note);
        }
    }
}

/// The tool ends or hangs at each of its changes, and the program goes on. That is one failure, and five updates.
#[test]
fn a_tool_dies_or_hangs_at_any_moment() {
    let (_, film) = World::one_of_each().film(&["--json"]);
    let changing = film.ran.iter().map(|r| (r, film.steps[r.from..r.to].iter().filter(|s| s.who == Some(r.pid)).count()));
    let mut moments = 0;
    for (tool, changes) in changing.filter(|(r, changes)| *changes > 0 && !r.line.starts_with("git")) {
        let line = tool.line.split(" /").next().unwrap();
        assert!(changes > 5, "{line} makes only {changes} changes, so this proves little");
        // The first of them is the note with its number, which its process writes before it is the tool.
        let own = changes - 1;
        for (how, seed) in [("die-at", 0), ("hang-at", 0), ("die-at", 5)] {
            for n in 1..=own {
                let w = World::one_of_each();
                if seed > 0 {
                    w.0.mix(seed + n as u64);
                }
                w.rule(&format!("{line} => {how} {n}"));
                let said = w.run(&["--json"]);
                let note = format!("{line}: {how} {n} of {own}, {}", said.out);
                assert_eq!(said.counts(), (Some(1), [5, 0, 0, 1]), "{note}");
                w.all_whole(&note);
                w.nothing_left(&note);
                comes_right(&w, &note);
                moments += 1;
            }
        }
    }
    println!("{moments} moments: a tool that ends or hangs while the program goes on");
}

/// A git that dies while it changes the copy of a clone.
#[test]
fn git_dies_at_any_moment() {
    for (command, changes) in [("pull --ff-only", 8), ("reset --hard", 8)] {
        for how in ["die-at", "hang-at"] {
            for n in 1..=changes {
                let w = World::with(&[TIDY], "1.0.0", "2.0.0");
                if command.starts_with("reset") {
                    w.git("world/origin/tidy-tests", &["commit", "-qa", "--amend", "-m", "written anew"]);
                }
                w.rule(&format!("{command} => {how} {n}"));
                let said = w.run(&["--json"]);
                let note = format!("git {command}: {how} {n}: {}", said.out);
                assert!(said.code == Some(0) && w.disk()["tidy-tests"] == "2.0.0" || said.names("failed") == ["tidy-tests"], "{note}");
                w.all_whole(&note);
                comes_right(&w, &note);
            }
        }
    }
}

/// A fault in the program itself ends one lane. The others go on, and what was not reached is not called fine.
#[test]
fn a_fault_of_its_own_is_a_failure() {
    let (_, film) = World::one_of_each().film(&["--json"]);
    let own = film.steps.iter().filter(|s| s.who.is_none()).count();
    let mut lanes = 0;
    for n in 1..=own {
        let w = World::one_of_each();
        w.0.break_at(Some(n));
        let said = w.run(&["--json"]);
        w.0.break_at(None);
        // Before the first lane and after the last one a fault ends the program, which is the same as killing it.
        if said.code.is_some() {
            let (failed, updated) = (said.names("failed"), said.names("updated"));
            assert!(said.json()["unchanged"] == 0 && updated.len() >= 4, "a fault at {n}: {}", said.out);
            let lane = failed.iter().filter(|f| f.contains(' ')).count();
            assert!(lane == 1 && failed.len() - lane + updated.len() >= 5, "a fault at {n}: {}", said.out);
            w.all_whole(&format!("a fault at {n}"));
            lanes += 1;
        }
        comes_right(&w, &format!("a fault at {n}"));
    }
    assert!(lanes * 10 > own * 8, "only {lanes} of {own} faults were inside a lane");
}

/// A skill it has seen before, with a new version waiting.
fn known((kind, name): (&str, &str)) -> World {
    if kind == "clone" {
        return World::with(&[(kind, name)], "1.0.0", "2.0.0");
    }
    let w = World::with(&[(kind, name)], "1.0.0", "1.0.0");
    assert_eq!(w.run(&["--json"]).counts(), (Some(0), [0, 1, 0, 0]));
    w.newer(if kind == "gh" { "gh/made-up/skills/colour-check" } else { "skills/type-hints" });
    w
}

/// Saves an edit at each change of a run, and wants it back afterwards.
#[test]
fn an_edit_at_any_moment_stays() {
    for (kind, name) in [COLOUR, TIDY] {
        let first = known((kind, name));
        let changes = World(first.0.again()).film(&["--json"]).1.steps.len();
        for n in 1..=changes {
            let w = World(first.0.again());
            w.0.meddle(n, &w.at(&format!("home/{name}/guide/a.md")), "my own words\nVersion 1.0.0\n");
            let said = w.run(&["--json"]);
            w.still_mine(name, &format!("{n} of {changes}: {}", said.out));
            w.all_whole(&format!("{name} edited at {n}"));
            w.nothing_left(name);
            w.run(&["--json"]);
            w.still_mine(name, &format!("{n} of {changes}, one run later"));
        }
    }
}

/// The skills program writes in the real folder, so an edit is safe until it starts.
#[test]
fn an_edit_before_the_skills_program_starts_stays() {
    let first = known(HINTS);
    let (_, film) = World(first.0.again()).film(&["--json"]);
    let start = film.ran.iter().find(|r| r.line.starts_with("pnpm")).unwrap().from;
    for n in 1..start {
        let w = World(first.0.again());
        w.0.meddle(n, &w.at("home/.agents/skills/type-hints/guide/a.md"), "my own words\nVersion 1.0.0\n");
        let said = w.run(&["--json"]);
        w.still_mine(".agents/skills/type-hints", &format!("{}: {}", film.about(n), said.out));
        assert!(said.names("updated").is_empty(), "{}", said.out);
    }
}

/// The first run is killed while the second waits for it. The second puts everything right and does the rest.
#[test]
fn a_run_that_is_killed_while_another_waits_is_put_right() {
    let mut dice = Dice(5);
    for (i, film) in films(&World::one_of_each()).iter().enumerate() {
        for until in film.locked..=film.steps.len() {
            let from = film.locked + dice.roll(until - film.locked + 1);
            let w = World(film.going_on_at(from, until, dice.0));
            let said = w.run(&["--json"]);
            let note = format!("order {i}, killed at {}, the second came at {from}: {}{}", film.about(until), said.out, said.err);
            assert_eq!(said.code, Some(0), "{note}");
            w.0.settle();
            w.all_are("2.0.0", &note);
            w.nothing_left(&note);
        }
    }
}

/// A number is used again after its process has ended. Whoever has it now has nothing to do with this.
#[test]
fn a_stranger_with_the_number_of_a_tool_is_left_alone() {
    let (_, film) = World::one_of_each().film(&["--json"]);
    for r in film.ran.iter().filter(|r| r.line.starts_with("gemini") || r.line.starts_with("pnpm")) {
        let w = World(film.killed_at(r.to - 1, false, 0));
        w.0.add_process(r.pid);
        w.run(&["last"]);
        assert_eq!(w.0.alive(), [r.pid], "{} was ended", r.line);
        w.all_whole("a stranger");
    }
}

/// A tool that nothing can end still writes. Nothing is put back under its hands, and that is said.
#[test]
fn nothing_is_put_back_while_the_tool_still_writes() {
    let (_, film) = World::with(&[MAPS], "1.0.0", "2.0.0").film(&["--json"]);
    let tool = film.ran.iter().find(|r| r.line.starts_with("gemini")).unwrap();
    for n in tool.from + 2..tool.to {
        let w = World(film.killed_at(n, true, n as u64));
        w.0.set("NOTHING_ENDS", Some("1"));
        let last = w.run(&["last", "--json"]);
        let ended = w.0.alive().is_empty();
        assert!(ended || last.code == Some(1) && last.names("notPutBack") == ["map-maker"], "{}: {}", film.about(n), last.out);
        assert!(w.run(&["nudge"]).out.contains("map-maker could not be put back"), "{}", film.about(n));
        w.0.set("NOTHING_ENDS", None);
        comes_right(&w, &film.about(n));
    }
}

/// The only whole copy stays until it is back in its place, and until then the skill is never called fine.
#[test]
fn a_version_that_cannot_be_put_back_is_kept() {
    let above = "home/.gemini/extensions";
    let (mut stuck, mut fine) = (0, 0);
    for n in 1..=10 {
        for program_too in [false, true] {
            let note = format!("die-at {n}, and the program: {program_too}");
            let mut w = World::with(&[MAPS], "1.0.0", "2.0.0");
            if program_too {
                let (_, film) = w.film(&["--json"]);
                let tool = film.ran.iter().find(|r| r.line.starts_with("gemini")).unwrap();
                w = World(film.killed_at(tool.from + 1 + n, false, 0));
                w.mode(above, 0o555);
            } else {
                w.mode(above, 0o555);
                w.rule(&format!("gemini => die-at {n}"));
                let first = w.run(&["--json"]);
                assert_eq!(first.names("failed"), ["map-maker"], "{note}: {}", first.out);
                w.calm();
            }
            let broken = w.disk()["map-maker"].starts_with("BROKEN");
            let (last, json, nudge) = (w.run(&["last"]), w.run(&["last", "--json"]), w.run(&["nudge"]));
            if broken && w.disk()["map-maker"].starts_with("BROKEN") {
                stuck += 1;
                assert!(last.code == Some(1) && !last.out.contains("has been put back"), "{note}: {}", last.out);
                assert!(last.out.contains("map-maker could not be put back"), "{note}: {}", last.out);
                assert_eq!((json.code, json.names("notPutBack")), (Some(1), vec!["map-maker".to_string()]), "{note}: {}", json.out);
                assert!(nudge.out.contains("map-maker could not be put back"), "{note}: {}", nudge.out);
                let second = w.run(&["--json"]);
                assert!(
                    second.code == Some(1) && second.json()["unchanged"] == 0 && second.names("updated").is_empty(),
                    "{note}: {}",
                    second.out
                );
                assert!(second.out.contains("could not be put back"), "{note}: {}", second.out);
            } else {
                fine += 1;
            }
            w.mode(above, 0o755);
            comes_right(&w, &note);
        }
    }
    assert!(stuck >= 8 && fine > 0, "{stuck} stuck, {fine} fine");
}

/// What one skill needs from the person must not undo the update of its neighbour.
#[test]
fn a_neighbour_keeps_its_update_when_one_cannot_be_put_back() {
    for n in 1.. {
        let w = World::with(&[("skills", "error-words"), HINTS], "1.0.0", "2.0.0");
        w.copy("home/.agents/skills/type-hints", "home/.cursor/skills/type-hints");
        w.mode("home/.cursor/skills", 0o555);
        w.rule(&format!("pnpm => die-at {n}"));
        let said = w.run(&["--json"]);
        let to_the_end = !said.out.contains("pnpm was ended");
        if to_the_end {
            assert!(n > 20, "the tool makes only {n} changes");
            assert_eq!(
                (said.names("updated"), said.names("failed")),
                (vec!["error-words".into()], vec!["type-hints".into()]),
                "{}",
                said.out
            );
            assert!(said.out.contains("could not be put back"), "{}", said.out);
        }
        w.mode("home/.cursor/skills", 0o755);
        w.calm();
        w.run(&["last"]);
        w.all_whole(&format!("two skills of one tool, {n}: {}", said.out));
        w.nothing_left("two skills of one tool");
        assert_eq!(w.disk()["error-words"], if to_the_end { "2.0.0" } else { "1.0.0" }, "{n}: {}", said.out);
        if to_the_end {
            break;
        }
    }
}

/// A disk that fills up or refuses at any one change of the program is never the reason for half a skill.
#[test]
fn a_disk_that_refuses_once_breaks_nothing() {
    let (_, film) = World::one_of_each().film(&["--json"]);
    let own = film.steps.iter().filter(|s| s.who.is_none()).count();
    for n in 1..=own {
        let w = World::one_of_each();
        w.0.refuse_at(Some(n));
        let said = w.run(&["--json"]);
        w.0.refuse_at(None);
        // Without a place for its notes it does nothing at all, and says so.
        if said.out.is_empty() || !said.json()["error"].is_null() {
            assert!(said.out.is_empty() || said.code == Some(1), "the disk refuses at {n}: {}", said.out);
            assert!(w.disk().values().all(|v| v == "1.0.0"), "the disk refuses at {n}: {}{:?}", said.out, w.disk());
        } else {
            let (code, [updated, unchanged, skipped, failed]) = said.counts();
            let disk = w.disk();
            let really = disk.values().filter(|v| *v == "2.0.0").count();
            assert!(unchanged + skipped == 0 && updated <= really, "the disk refuses at {n}: {}{disk:?}", said.out);
            assert!(updated + failed >= 6 && (code == Some(1)) == (failed > 0), "the disk refuses at {n}: {}", said.out);
        }
        comes_right(&w, &format!("the disk refuses at {n}: {}{}", said.out, said.err));
    }
}

/// The judge itself: whatever is taken from a skill or added to it, it says so.
#[test]
fn the_judge_sees_every_kind_of_damage() {
    let w = World::one_of_each();
    for (kind, name) in EACH {
        let short = name.rsplit('/').next().unwrap();
        let place = match kind {
            "claude" => format!("home/.claude/plugins/cache/{name}/1.0.0/skills/{short}"),
            "codex" => format!("home/.codex/.tmp/marketplaces/{name}"),
            "gemini" => format!("home/.gemini/extensions/{name}"),
            "skills" => format!("home/.agents/skills/{name}"),
            _ => format!("home/{name}"),
        };
        for file in ["SKILL.md", "guide/a.md", "guide/b.md", "run-1.0.0.sh"] {
            for how in ["gone", "empty", "newer", "one more"] {
                let w = World(w.0.again());
                let file = format!("{place}/{file}");
                match how {
                    "gone" => w.drop(&file),
                    "empty" => w.put(&file, ""),
                    "newer" => w.put(&file, "Version 2.0.0\n"),
                    _ => w.put(&format!("{file}.md"), "Version 1.0.0\n"),
                }
                assert!(w.disk()[short].starts_with("BROKEN"), "{file} is {how}, and the judge calls it {}", w.disk()[short]);
            }
        }
    }
    assert_eq!(json!(w.disk()).as_object().unwrap().len(), 6);
}
