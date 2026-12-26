//! One failing, hanging or killed tool never stops the others, and never leaves a skill half updated or lost. Here the
//! program, the tool and both are killed at every step there is.
mod world;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::thread::sleep;
use std::time::Duration;
use world::World;

const TOOLS: [(&str, &str); 6] = [
    ("claude", "plugin update"),
    ("codex", "plugin marketplace upgrade"),
    ("gemini", "extensions update"),
    ("gh", "skill update"),
    ("pnpm", "skills update"),
    ("claude", "plugin marketplace update"),
];

/// After anything at all, looking at the last answer is enough to have every skill whole again, and one quiet run
/// brings every skill to its newest version.
#[track_caller]
fn comes_right(w: &World, note: &str) {
    w.calm();
    w.run(&["last"]);
    w.all_whole(&format!("{note}, after a look"));
    let said = w.run(&["--json"]);
    assert_eq!(said.code, Some(0), "{note}: {}{}", said.out, said.err);
    let disk = w.disk();
    assert!(disk.len() == 6 && disk.values().all(|v| v == "2.0.0"), "{note}: {disk:?}");
    w.nothing_left(note);
}

/// How many steps the tool takes when nothing goes wrong.
fn steps_of(line: &str) -> usize {
    let w = World::one_of_each();
    w.rule(&format!("{line} => count"));
    assert_eq!(w.run(&["--json"]).code, Some(0));
    fs::read_to_string(w.dir.join("world/steps")).unwrap().lines().count()
}

fn at_every_step(which: usize, how: &str, env: &[(&str, &str)]) {
    let (tool, words) = TOOLS[which];
    let line = format!("{tool} {}{words}", if tool == "pnpm" { "dlx " } else { "" });
    let steps = steps_of(&line);
    assert!(steps >= 3, "{line} takes only {steps} steps, so this proves nothing");
    println!("{steps} moments: {line}, {how}");
    for n in 1..=steps {
        let note = format!("{line}: {how} {n}");
        let w = World::one_of_each();
        // A tool that goes on alone takes its time, or it would have ended before anyone looks.
        w.rule(&format!("{line} => {how} {n}{}", if how == "parent-at" { "; each 15" } else { "" }));
        let said = w.run_with(&["--json"], env);
        if how == "parent-at" || how == "both-at" {
            assert_eq!(said.code, None, "{note}: the program should have been killed");
            if how == "parent-at" {
                w.run(&["last"]);
                w.all_whole(&format!("{note}, at the first look"));
                sleep(Duration::from_millis(15 * (steps - n) as u64 + 50));
                w.all_whole(&format!("{note}, when the tool would have ended"));
            }
        } else {
            assert_eq!(said.code, Some(1), "{note}: {}", said.out);
            let answer = said.json();
            assert_eq!(answer["failed"].as_array().unwrap().len(), 1, "{note}: {answer}");
            assert_eq!(answer["updated"].as_array().unwrap().len(), 5, "{note}: {answer}");
            w.all_whole(&note);
            w.nothing_left(&note);
        }
        comes_right(&w, &note);
    }
}

macro_rules! every_step {
    ($($name:ident: $which:expr, $how:expr;)*) => {$(
        #[test]
        fn $name() {
            at_every_step($which, $how, if $how == "hang-at" { &[("SKILLS_UPDATE_LIMIT", "2")] } else { &[] });
        }
    )*};
}

every_step! {
    claude_dies: 0, "die-at";
    codex_dies: 1, "die-at";
    gemini_dies: 2, "die-at";
    gh_dies: 3, "die-at";
    skills_dies: 4, "die-at";
    a_marketplace_dies: 5, "die-at";
    claude_goes_on_alone: 0, "parent-at";
    codex_goes_on_alone: 1, "parent-at";
    gemini_goes_on_alone: 2, "parent-at";
    gh_goes_on_alone: 3, "parent-at";
    skills_goes_on_alone: 4, "parent-at";
    claude_and_the_program_die: 0, "both-at";
    codex_and_the_program_die: 1, "both-at";
    gemini_and_the_program_die: 2, "both-at";
    gh_and_the_program_die: 3, "both-at";
    skills_and_the_program_die: 4, "both-at";
    claude_hangs: 0, "hang-at";
    codex_hangs: 1, "hang-at";
    gemini_hangs: 2, "hang-at";
    gh_hangs: 3, "hang-at";
    skills_hangs: 4, "hang-at";
}

fn own_steps(w: &World, env: &[(&str, &str)]) -> usize {
    let log = w.dir.join("steps");
    let _ = fs::remove_file(&log);
    w.run_with(&["--json"], &[&[("STEP_LOG", log.to_str().unwrap())], env].concat());
    fs::read_to_string(log).unwrap().lines().count()
}

/// Kills the program itself at every step of its own, a quarter of them in each test so they run side by side.
fn program_dies(quarter: usize) {
    let steps = own_steps(&World::one_of_each(), &[]);
    assert!(steps > 60, "only {steps} steps");
    println!("{} moments: the program, killed", (1..=steps).filter(|n| n % 4 == quarter).count());
    for n in (1..=steps).filter(|n| n % 4 == quarter) {
        let w = World::one_of_each();
        let said = w.run_with(&["--json"], &[("STEP_KILL", &n.to_string())]);
        // Lanes run side by side, so the last steps are not always reached.
        assert!(said.code.is_none() || n + 8 > steps, "step {n} of {steps} did not kill it");
        comes_right(&w, &format!("the program at step {n}"));
    }
}

#[test]
fn the_program_dies_1() {
    program_dies(0);
}
#[test]
fn the_program_dies_2() {
    program_dies(1);
}
#[test]
fn the_program_dies_3() {
    program_dies(2);
}
#[test]
fn the_program_dies_4() {
    program_dies(3);
}

/// Putting things back can be cut off too, as often as it likes.
#[test]
fn the_repair_dies_as_well() {
    for (tool, how) in [
        ("gemini extensions update", "both-at 4"),
        ("codex plugin marketplace upgrade", "both-at 7"),
        ("pnpm dlx skills update", "both-at 3"),
        ("claude plugin update", "both-at 5"),
    ] {
        for n in 1..=8 {
            let w = World::one_of_each();
            w.rule(&format!("{tool} => {how}"));
            assert_eq!(w.run(&["--json"]).code, None);
            for again in [n, 1, n] {
                w.run_with(&["last"], &[("STEP_KILL", &again.to_string())]);
            }
            comes_right(&w, &format!("{tool}: the repair at step {n}"));
        }
    }
}

/// Saves an edit while the program stands still at one step, and wants it back afterwards.
#[test]
fn an_edit_at_any_moment_stays() {
    for (kind, name, step) in [
        ("gh", ".claude/skills/colour-check", "note"),
        ("gh", ".claude/skills/colour-check", "opened"),
        ("gh", ".claude/skills/colour-check", "swap"),
        ("clone", ".codex/skills/tidy-tests", "note"),
        ("clone", ".codex/skills/tidy-tests", "opened"),
        ("clone", ".codex/skills/tidy-tests", "swap"),
        ("skills", "type-hints", "note"),
    ] {
        let w = World::new("empty");
        w.add(kind, name, "1.0.0", "2.0.0");
        let log = w.dir.join("steps");
        let file = if kind == "skills" { w.home(".agents/skills/type-hints") } else { w.home(name) }.join("guide/a.md");
        let said = std::thread::scope(|s| {
            let run = s.spawn(|| w.run_with(&["--json"], &[("STEP_LOG", log.to_str().unwrap()), ("STEP_WAIT", step)]));
            w.until(step, || fs::read_to_string(&log).unwrap_or_default().lines().any(|l| l.ends_with(&format!(" {step}"))));
            fs::write(&file, "my own words\nVersion 1.0.0\n").unwrap();
            run.join().unwrap()
        });
        assert!(fs::read_to_string(&file).unwrap().contains("my own words"), "{name} at {step}: the edit is lost. {}", said.out);
        assert!(
            !said.json()["skipped"].as_array().unwrap().is_empty() || !said.json()["failed"].as_array().unwrap().is_empty(),
            "{name} at {step}: {}",
            said.out
        );
        w.all_whole(&format!("{name} edited at {step}"));
        w.nothing_left(name);
    }
}

/// A fault in the program itself ends one lane. The others go on, and what was not reached is not called fine.
#[test]
fn a_fault_of_its_own_is_a_failure() {
    let steps = own_steps(&World::one_of_each(), &[]);
    for n in (1..=steps).step_by(3) {
        let w = World::one_of_each();
        let said = w.run_with(&["--json"], &[("STEP_PANIC", &n.to_string())]);
        let answer = said.json();
        let (failed, updated) = (said.names("failed"), said.names("updated"));
        assert!(answer["unchanged"] == 0 && !failed.is_empty() && updated.len() >= 4, "a fault at step {n}: {answer}");
        let lane = failed.iter().any(|f| f.contains(' '));
        assert!(lane && failed.iter().filter(|f| !f.contains(' ')).count() + updated.len() >= 5, "a fault at step {n}: {answer}");
        w.all_whole(&format!("a fault at step {n}"));
        comes_right(&w, &format!("a fault at step {n}"));
    }
}

/// Killed at the very moment a tool that writes starts. Only the tool itself can have written down who it is by then.
#[test]
fn killed_right_after_a_start() {
    for (kind, name, tool) in
        [("gemini", "map-maker", "gemini"), ("skills", "type-hints", "pnpm"), ("codex", "shell-safety", "codex plugin marketplace upgrade")]
    {
        let w = World::new("empty");
        w.add(kind, name, "1.0.0", "2.0.0");
        w.rule(&format!("{tool} => slow 300; hang-at 3"));
        assert_eq!(w.run_with(&["--json"], &[("STEP_KILL", "writing")]).code, None, "{tool}");
        w.run(&["last"]);
        w.all_whole(tool);
        sleep(Duration::from_millis(600));
        w.all_whole(&format!("{tool}, half a second later"));
        w.nothing_left(tool);
    }
}

/// One command updates several skills, each with copies of its own. It has to end before the first of them is put back.
#[test]
fn a_tool_that_goes_on_with_several_skills_is_ended_first() {
    let names = ["colour-check", "error-words", "map-maker", "page-speed", "table-reader", "tidy-tests", "type-hints", "unit-tests"];
    for n in [4, 11, 20] {
        let w = World::new("empty");
        for name in names {
            w.add("skills", name, "1.0.0", "2.0.0");
        }
        w.rule(&format!("pnpm => each 15; stubborn; parent-at {n}"));
        assert_eq!(w.run(&["--json"]).code, None, "{n}");
        // The look takes its time after each skill, so a tool that still lives gets to one that was put back already.
        w.run_with(&["last"], &[("STEP_WAIT", "closed"), ("STEP_WAIT_MS", "60")]);
        w.all_whole(&format!("{n}, at the first look"));
        sleep(Duration::from_millis(500));
        w.all_whole(&format!("{n}, half a second later"));
        w.nothing_left(&format!("{n}"));
    }
}

/// The only whole copy stays until it is back in its place, and until then the skill is never called fine.
#[test]
fn a_version_that_cannot_be_put_back_is_kept() {
    let w = World::new("empty");
    w.add("gemini", "map-maker", "1.0.0", "2.0.0");
    let above = w.home(".gemini/extensions");
    fs::set_permissions(&above, fs::Permissions::from_mode(0o555)).unwrap();
    w.rule("gemini => die-at 4");
    let first = w.run(&["--json"]);
    assert_eq!(first.names("failed"), ["map-maker"], "{}", first.out);
    w.calm();
    let last = w.run(&["last", "--json"]);
    assert_eq!(last.code, Some(1), "{}", last.out);
    let second = w.run(&["--json"]);
    assert!(second.code == Some(1) && second.json()["unchanged"] == 0 && second.names("updated").is_empty(), "{}", second.out);
    assert!(second.out.contains("could not be put back"), "{}", second.out);
    fs::set_permissions(&above, fs::Permissions::from_mode(0o755)).unwrap();
    comes_right_alone(&w, "map-maker", "once it can be put back");
}

/// The same as `comes_right`, for a world with one skill in it.
#[track_caller]
fn comes_right_alone(w: &World, name: &str, note: &str) {
    w.calm();
    w.run(&["last"]);
    w.run(&["last"]);
    w.all_whole(&format!("{note}, after a look"));
    let said = w.run(&["--json"]);
    assert_eq!((said.code, w.disk()[name].as_str()), (Some(0), "2.0.0"), "{note}: {}", said.out);
    w.nothing_left(note);
}

/// What one skill needs from the person must not undo the update of its neighbour.
#[test]
fn a_neighbour_keeps_its_update_when_one_cannot_be_put_back() {
    let w = World::new("empty");
    w.add("skills", "error-words", "1.0.0", "2.0.0");
    w.add("skills", "type-hints", "1.0.0", "2.0.0");
    let mine = w.home(".cursor/skills/type-hints");
    fs::create_dir_all(mine.parent().unwrap()).unwrap();
    std::process::Command::new("/bin/cp").arg("-pPR").arg(w.home(".agents/skills/type-hints")).arg(&mine).status().unwrap();
    fs::set_permissions(mine.parent().unwrap(), fs::Permissions::from_mode(0o555)).unwrap();
    w.rule("pnpm => die-at 14");
    let said = w.run(&["--json"]);
    fs::set_permissions(mine.parent().unwrap(), fs::Permissions::from_mode(0o755)).unwrap();
    assert!(said.names("failed").contains(&"type-hints".to_string()), "{}", said.out);
    w.calm();
    w.run(&["last"]);
    w.all_whole("two skills of one tool");
    w.nothing_left("two skills of one tool");
}

/// Folders on another disk cannot trade places with a copy on this one, so their copies are beside them.
#[test]
fn skills_on_another_disk_are_whole_as_well() {
    let far = [("STEP_FAR", "1")];
    let make = || {
        let w = World::new("empty");
        for name in ["colour-check", "page-speed", "review-notes"] {
            w.add("gh", &format!(".claude/skills/{name}"), "1.0.0", "1.0.0");
        }
        w.run_with(&["--json"], &far);
        fs::write(w.home(".claude/skills/page-speed/guide/a.md"), "my own words\nVersion 1.0.0\n").unwrap();
        for name in ["colour-check", "page-speed", "review-notes"] {
            for f in ["SKILL.md", "guide/a.md", "guide/b.md", "run-1.0.0.sh"] {
                let file = w.dir.join("world/newest/gh/made-up/skills").join(name).join(f);
                let text = fs::read_to_string(&file).unwrap().replace("Version 1.0.0", "Version 2.0.0");
                fs::remove_file(&file).unwrap();
                fs::write(w.dir.join("world/newest/gh/made-up/skills").join(name).join(f.replace("1.0.0", "2.0.0")), text).unwrap();
            }
        }
        w
    };
    let right = |w: &World, note: &str| {
        w.calm();
        w.run(&["last"]);
        w.all_whole(note);
        assert_eq!(w.run_with(&["--json"], &far).code, Some(0), "{note}");
        let disk = w.disk();
        assert_eq!(
            (disk["colour-check"].as_str(), disk["page-speed"].as_str(), disk["review-notes"].as_str()),
            ("2.0.0", "1.0.0", "2.0.0"),
            "{note}: {disk:?}"
        );
        assert!(
            fs::read_to_string(w.home(".claude/skills/page-speed/guide/a.md")).unwrap().contains("my own words"),
            "{note}: the edit is lost"
        );
        w.nothing_left(note);
    };
    let w = make();
    let said = w.run_with(&["--json"], &far);
    assert_eq!(
        (said.names("updated"), said.names("skipped")),
        (vec!["colour-check".to_string(), "review-notes".into()], vec!["page-speed".to_string()]),
        "{}",
        said.out
    );
    right(&w, "nothing went wrong");
    for n in [2, 6, 9, 12] {
        for how in ["die-at", "both-at"] {
            let w = make();
            w.rule(&format!("gh => {how} {n}"));
            w.run_with(&["--json"], &far);
            right(&w, &format!("{how} {n}"));
        }
    }
    for step in ["copy", "open", "opened", "swap", "swapped", "close", "closed"] {
        let w = make();
        assert_eq!(w.run_with(&["--json"], &[far[0], ("STEP_KILL", step)]).code, None, "{step}");
        right(&w, &format!("killed at {step}"));
    }
}

/// The skills program replaces the folders of other agents by links to its own. Each of them has to survive it.
#[test]
fn every_folder_of_a_skill_is_whole_after_a_kill() {
    for n in 1..=9 {
        let w = World::new("empty");
        w.add("skills", "type-hints", "1.0.0", "2.0.0");
        let second = w.home(".claude/skills/type-hints");
        fs::create_dir_all(second.parent().unwrap()).unwrap();
        std::process::Command::new("/bin/cp").arg("-pPR").arg(w.home(".agents/skills/type-hints")).arg(&second).status().unwrap();
        w.rule(&format!("pnpm => both-at {n}"));
        assert_eq!(w.run(&["--json"]).code, None, "{n}");
        w.run(&["last"]);
        for place in [".claude", ".agents"] {
            let text = fs::read_to_string(w.home(place).join("skills/type-hints/SKILL.md")).unwrap_or_default();
            assert!(text.contains("Version 1.0.0"), "{n}: {place} is not whole");
        }
        comes_right_alone(&w, "type-hints", &format!("two folders, {n}"));
    }
}
