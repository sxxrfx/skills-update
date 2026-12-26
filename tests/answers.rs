//! The answer never says "fine" about something that failed or was never tried, and says what to do in one screen.
mod world;
use serde_json::json;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;
use world::World;

const PASSWORD: &str =
    "Failed to clone marketplace repository: fatal: could not read Username for 'https://github.com': terminal prompts disabled";

#[test]
fn a_usual_day() {
    let w = World::new("usual");
    let said = w.run(&["--json"]);
    assert_eq!(said.code, Some(1));
    assert_eq!(said.names("updated"), ["release-notes", "sql-coach", "tidy-tests"]);
    let answer = said.json();
    assert_eq!((answer["unchanged"].clone(), said.names("skipped")), (json!(14), vec!["my-notes".to_string()]));
    assert_eq!(said.names("failed"), ["team-handbook", "map-maker"], "what needs the person comes first");
    let all: Vec<String> =
        w.run(&["all", "--json"]).json().as_array().unwrap().iter().map(|r| r["name"].as_str().unwrap().to_string()).collect();
    assert!(all.len() == 20 && all.is_sorted(), "{all:?}");
    let disk = w.disk();
    assert_eq!((disk["sql-coach"].as_str(), disk["tidy-tests"].as_str(), disk["team-handbook"].as_str()), ("1.5.0", "two", "3.2.0"));
    assert!(fs::read_to_string(w.home(".claude/skills/my-notes/guide/a.md")).unwrap().contains("my own words"));
    w.nothing_left("a usual day");
}

/// Plugins that are part of Claude Code have ids ending in `@builtin` and no source. The old program called every one
/// of them a failure.
#[test]
fn built_in_plugins_are_not_failures() {
    let w = World::new("empty");
    w.add("claude", "data/sql-coach", "1.0.0", "1.0.0");
    let said = w.run(&["--json"]);
    assert_eq!((said.code, said.json()["unchanged"].clone()), (Some(0), json!(1)));
    assert!(!said.out.contains("builtin") && !said.out.contains("part-of-claude"), "{}", said.out);
    assert!(!w.calls().iter().any(|c| c.contains("builtin")), "{:?}", w.calls());
}

/// Claude says "already up to date" about a plugin whose marketplace it could not refresh.
#[test]
fn a_plugin_is_not_fine_when_its_marketplace_was_not_reached() {
    let w = World::new("empty");
    w.add("claude", "data/sql-coach", "1.0.0", "2.0.0");
    w.add("claude", "team/team-handbook", "1.0.0", "1.0.0");
    w.unreachable("team", PASSWORD);
    let said = w.run(&["--json"]);
    assert_eq!((said.names("updated"), said.names("failed")), (vec!["sql-coach".to_string()], vec!["team-handbook".to_string()]));
    let why = &said.json()["failed"][0];
    assert_eq!(
        (why["why"].as_str(), why["fix"].as_str(), why["needsYou"].as_bool()),
        (Some("GitHub asked for a password."), Some("gh auth login"), Some(true))
    );
    assert!(!w.calls().iter().any(|c| c.contains("plugin update team-handbook")));
}

/// Gemini CLI ends with 0 and says "already up to date" when it could not look.
#[test]
fn an_extension_is_not_fine_when_the_check_failed() {
    let w = World::new("empty");
    w.add("gemini", "map-maker", "1.0.0", "2.0.0");
    w.unreachable("map-maker", "connect ETIMEDOUT 203.0.113.7:443");
    assert_eq!(w.run(&["--json"]).names("failed"), ["map-maker"]);
}

/// gh names one skill of a repository it cannot reach, and is silent about the others.
#[test]
fn every_skill_of_a_lost_repository_fails() {
    let w = World::new("empty");
    for name in ["colour-check", "page-speed", "review-notes"] {
        w.add("gh", &format!(".claude/skills/{name}"), "one", "two");
    }
    w.unreachable("made-up/skills", "HTTP 404: Not Found (https://api.github.com/repos/made-up/skills)");
    let said = w.run(&["--json"]);
    assert_eq!(said.names("failed").len(), 3);
    assert!(said.json()["failed"].as_array().unwrap().iter().all(|f| f["needsYou"] == true));
}

#[test]
fn one_broken_skill_does_not_stop_its_neighbours() {
    let w = World::new("empty");
    for name in ["colour-check", "page-speed", "review-notes"] {
        w.add("gh", &format!(".claude/skills/{name}"), "one", "two");
    }
    fs::create_dir_all(w.dir.join("world/breaks")).unwrap();
    fs::write(w.dir.join("world/breaks/page-speed"), "").unwrap();
    let said = w.run(&["--json"]);
    assert_eq!((said.names("updated").len(), said.names("failed")), (2, vec!["page-speed".to_string()]));
    let disk = w.disk();
    assert_eq!((disk["page-speed"].as_str(), disk["review-notes"].as_str()), ("one", "two"));
}

/// A folder that cannot be read cannot be copied, so it is left alone. The others go on.
#[test]
fn a_skill_that_cannot_be_copied_is_left_alone() {
    let w = World::new("empty");
    for name in ["colour-check", "page-speed"] {
        w.add("gh", &format!(".claude/skills/{name}"), "one", "two");
    }
    let locked = w.home(".claude/skills/page-speed/guide");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let said = w.run(&["--json"]);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!((said.names("updated"), said.names("failed")), (vec!["colour-check".to_string()], vec!["page-speed".to_string()]));
    w.all_whole("a folder without permission");
}

/// "Updated" with nothing new on the disk is a failure, whoever says it.
#[test]
fn a_tool_that_only_says_so_is_not_believed() {
    let w = World::new("empty");
    w.add("claude", "data/sql-coach", "1.0.0", "2.0.0");
    w.rule("claude plugin update => lie");
    let said = w.run(&["--json"]);
    assert_eq!(said.names("failed"), ["sql-coach"]);
    assert!(said.out.contains("nothing changed on the disk"), "{}", said.out);
}

/// Exit codes and warnings mean nothing by themselves: here a tool ends with 7 and warns, and still did its work.
#[test]
fn the_result_counts_and_not_the_exit_code() {
    let w = World::new("empty");
    w.add("claude", "data/sql-coach", "1.0.0", "2.0.0");
    w.rule("claude plugin update => exit 7");
    let said = w.run(&["--json"]);
    assert_eq!((said.code, said.names("updated")), (Some(0), vec!["sql-coach".to_string()]));
}

/// An update that was cut off leaves half a version folder, and Claude takes it as it is.
#[test]
fn half_a_plugin_is_filled_in() {
    let w = World::new("empty");
    w.add("claude", "data/sql-coach", "1.0.0", "2.0.0");
    let half = w.home(".claude/plugins/cache/data/sql-coach/2.0.0/skills/sql-coach");
    fs::create_dir_all(&half).unwrap();
    fs::write(half.join("SKILL.md"), "---\nna").unwrap();
    assert_eq!(w.run(&["--json"]).names("updated"), ["sql-coach"]);
    assert_eq!(w.disk()["sql-coach"], "2.0.0");
}

#[test]
fn a_damaged_plugin_without_an_update_is_repaired() {
    let w = World::new("empty");
    w.add("claude", "data/sql-coach", "1.0.0", "1.0.0");
    w.run(&["--json"]);
    fs::remove_file(w.home(".claude/plugins/cache/data/sql-coach/1.0.0/skills/sql-coach/SKILL.md")).unwrap();
    let said = w.run(&["--json"]);
    assert_eq!(said.json()["updated"][0]["from"], "damaged");
    assert_eq!(w.disk()["sql-coach"], "1.0.0");
}

#[test]
fn your_own_edits_stay() {
    let w = World::one_of_each();
    w.run(&["--json"]);
    let mine = [".claude/skills/colour-check", ".agents/skills/type-hints", ".codex/skills/tidy-tests"];
    for skill in mine {
        fs::write(w.home(skill).join("guide/a.md"), "my own words\nVersion 2.0.0\n").unwrap();
    }
    let said = w.run(&["--json"]);
    assert_eq!((said.code, said.names("skipped").len(), said.json()["unchanged"].clone()), (Some(0), 3, json!(3)), "{}", said.out);
    for skill in mine {
        assert!(fs::read_to_string(w.home(skill).join("guide/a.md")).unwrap().contains("my own words"), "{skill}");
    }
}

/// An editor or a shell prompt keeps asking git about the folder, and git leaves its lock there for a moment each time.
#[test]
fn a_clone_someone_is_looking_at_is_updated() {
    let clone = ".codex/skills/tidy-tests";
    for n in 0..6 {
        let w = World::new("empty");
        w.add("clone", clone, "1.0.0", "2.0.0");
        let lock = w.home(clone).join(".git/index.lock");
        if n == 0 {
            fs::write(&lock, "").unwrap();
        }
        let done = std::sync::atomic::AtomicBool::new(n == 0);
        let said = std::thread::scope(|s| {
            for _ in 0..2 {
                s.spawn(|| {
                    while !done.load(std::sync::atomic::Ordering::Relaxed) {
                        let _ = fs::write(&lock, "");
                        let _ = fs::remove_file(&lock);
                    }
                });
            }
            let said = w.run(&["--json"]);
            done.store(true, std::sync::atomic::Ordering::Relaxed);
            said
        });
        assert_eq!(said.names("updated"), ["tidy-tests"], "{n}: {}", said.out);
        assert_eq!(w.disk()["tidy-tests"], "2.0.0", "{n}");
    }
}

/// A tool that ignores a polite request to stop, and one whose helper goes on writing.
#[test]
fn a_tool_that_does_not_want_to_stop_is_stopped() {
    let w = World::one_of_each();
    w.rule("gemini => stubborn; hang-at 3; child");
    let said = w.run_with(&["--json"], &[("SKILLS_UPDATE_LIMIT", "3")]);
    assert_eq!((said.names("failed"), said.names("updated").len()), (vec!["map-maker".to_string()], 5));
    assert!(said.out.contains("did not answer in time"));
    w.all_whole("a stubborn tool");
}

#[test]
fn a_helper_that_outlives_its_tool_is_ended() {
    for tool in ["claude plugin update", "gemini", "gh skill", "pnpm"] {
        let w = World::one_of_each();
        w.rule(&format!("{tool} => child"));
        let began = std::time::Instant::now();
        w.run(&["--json"]);
        assert!(began.elapsed() < Duration::from_secs(20));
        let of = |d: &std::path::Path| fs::read_to_string(d).map(|t| t.len()).unwrap_or(0);
        let late: Vec<_> = [
            ".gemini/extensions/map-maker/late",
            ".agents/skills/type-hints/late",
            ".claude/skills/colour-check/late",
            ".claude/plugins/cache/data/sql-coach/2.0.0/late",
        ]
        .map(|f| w.home(f))
        .into();
        let before: Vec<_> = late.iter().map(|f| of(f)).collect();
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(before, late.iter().map(|f| of(f)).collect::<Vec<_>>(), "{tool}: its helper still writes");
    }
}

#[test]
fn two_runs_take_turns_and_the_second_shows_the_first() {
    let w = World::one_of_each();
    w.rule("claude plugin list => slow 600");
    std::thread::scope(|s| {
        let daily = s.spawn(|| w.run(&["--daily"]));
        std::thread::sleep(Duration::from_millis(250));
        let by_hand = w.run(&["--json"]);
        assert_eq!(daily.join().unwrap().code, Some(0));
        assert!(by_hand.err.contains("Another update is running"), "{}", by_hand.err);
        assert_eq!(by_hand.names("updated").len(), 6, "{}", by_hand.out);
    });
    assert_eq!(w.calls().iter().filter(|c| c.starts_with("claude plugin list")).count(), 1);
    w.all_whole("two runs");
}

#[test]
fn eight_runs_at_once_end_well() {
    let w = World::one_of_each();
    std::thread::scope(|s| {
        for i in 0..8 {
            let w = &w;
            s.spawn(move || assert_eq!(w.run(&[if i % 2 == 0 { "--daily" } else { "--json" }]).code, Some(0)));
        }
    });
    assert!(w.disk().values().all(|v| v == "2.0.0"), "{:?}", w.disk());
    w.nothing_left("eight runs");
}

#[test]
fn a_run_that_is_killed_while_another_waits_is_put_right() {
    let w = World::one_of_each();
    w.rule("gemini => hang-at 4");
    let mut first = w.command(&["--daily"]).spawn().unwrap();
    w.until("the hanging update", || w.calls().iter().any(|c| c.starts_with("gemini")) && w.disk()["map-maker"] != "1.0.0");
    std::thread::scope(|s| {
        let second = s.spawn(|| w.run(&["--json"]));
        std::thread::sleep(Duration::from_millis(200));
        w.calm();
        first.kill().unwrap();
        first.wait().unwrap();
        assert_eq!(second.join().unwrap().code, Some(0));
    });
    assert!(w.disk().values().all(|v| v == "2.0.0"), "{:?}", w.disk());
}

#[test]
fn stopping_leaves_everything_whole_and_says_how_far_it_was() {
    let w = World::one_of_each();
    w.rule("gemini => hang-at 4");
    let out = w.dir.join("said");
    let mut run = w.command(&[]).stderr(fs::File::create(&out).unwrap()).stdout(std::process::Stdio::null()).spawn().unwrap();
    // Until the five others are done and only the hanging one still has its copies.
    let open = || fs::read_dir(w.state().join("open")).map_or(0, Iterator::count);
    w.until("five skills", || {
        w.disk().iter().all(|(name, v)| if name == "map-maker" { v.starts_with("BROKEN") } else { v == "2.0.0" }) && open() == 1
    });
    std::process::Command::new("/bin/kill").args(["-INT", &run.id().to_string()]).status().unwrap();
    assert_eq!(run.wait().unwrap().code(), Some(130));
    let said = fs::read_to_string(out).unwrap();
    assert!(said.contains("Stopped. 5 of 6 were checked."), "{said}");
    w.all_whole("stopped");
    let last = w.run(&["last"]);
    assert!(last.out.contains("1 not checked, because the run was stopped."), "{}", last.out);
}

#[test]
fn no_internet_is_one_message() {
    let w = World::one_of_each();
    let lost = "Could not resolve host: github.com";
    for tool in ["claude plugin marketplace update", "codex plugin marketplace upgrade", "gemini", "gh", "pnpm", "git -C"] {
        w.rule(&format!("{tool} => fail {lost}"));
    }
    let said = w.run(&[]);
    assert_eq!(said.code, Some(1));
    assert!(said.out.starts_with("No internet, so nothing was updated\nYour 6 skills are as they were."), "{}", said.out);
    assert_eq!(w.run(&["nudge"]).out, "", "no internet is not something a person has to repair");
}

#[test]
fn without_any_tool_there_is_nothing_to_do() {
    let w = World::new("empty");
    for tool in fs::read_dir(w.dir.join("bin")).unwrap().flatten() {
        fs::remove_file(tool.path()).unwrap();
    }
    let said = w.run(&[]);
    assert_eq!(said.code, Some(0));
    assert!(said.out.contains("No skills to update\nNo agent such as Claude Code or Codex was found"), "{}", said.out);
}

/// A tool that disappears is a failure once. After that it is only mentioned.
#[test]
fn a_tool_that_is_gone_is_said_once() {
    let w = World::one_of_each();
    w.run(&["--json"]);
    fs::remove_file(w.dir.join("bin/gemini")).unwrap();
    assert_eq!(w.run(&["--json"]).names("failed"), ["map-maker"]);
    let later = w.run(&["--json"]);
    assert_eq!((later.code, later.names("skipped")), (Some(0), vec!["map-maker".to_string()]));
}

/// The old program was written in Node, and the daily job stopped whenever the Node it named was gone. Nothing here
/// may start Node, except the skills program, which needs it itself.
#[test]
fn it_does_not_need_node() {
    let w = World::one_of_each();
    fs::remove_file(w.dir.join("bin/pnpm")).unwrap();
    fs::remove_file(w.dir.join("bin/npx")).unwrap();
    let said = w.run(&["--daily"]);
    assert_eq!(said.code, Some(1));
    let last = w.run(&["last", "--json"]);
    assert_eq!((last.names("updated").len(), last.names("failed")), (5, vec!["type-hints".to_string()]), "{}", last.out);
    assert!(last.out.contains("needs pnpm or npx"));
}

#[test]
fn named_skills_only() {
    let w = World::one_of_each();
    let said = w.run(&["map-maker", "--json"]);
    assert_eq!(said.names("updated"), ["map-maker"]);
    let disk = w.disk();
    assert_eq!((disk["map-maker"].as_str(), disk["sql-coach"].as_str(), disk["tidy-tests"].as_str()), ("2.0.0", "1.0.0", "1.0.0"));
    assert_eq!(w.run(&["map-maker"]).out, "map-maker did not change\n");
    let wrong = w.run(&["map-makr"]);
    assert_eq!((wrong.code, wrong.err.as_str()), (Some(2), "No skill is called map-makr. Did you mean skills-update map-maker?\n"));
}

/// What the daily run updated is news until a person has seen it.
#[test]
fn the_daily_run_is_not_forgotten() {
    let w = World::one_of_each();
    assert_eq!(w.run(&["--daily"]).out, "");
    std::thread::sleep(Duration::from_millis(1100));
    let by_hand = w.run(&[]);
    assert!(by_hand.out.starts_with("6 updated today at "), "{}", by_hand.out);
    assert!(w.run(&[]).out.starts_with("Nothing new\n6 unchanged."));
}

#[test]
fn a_new_terminal_is_quiet_unless_something_needs_you() {
    let w = World::new("empty");
    w.add("claude", "data/sql-coach", "1.0.0", "2.0.0");
    w.add("claude", "team/team-handbook", "1.0.0", "2.0.0");
    assert_eq!(w.run(&["nudge"]).out, "");
    w.unreachable("team", "connect ETIMEDOUT 203.0.113.7:443");
    w.run(&["--daily"]);
    assert_eq!(w.run(&["nudge"]).out, "", "a server that is away for a day needs nobody");
    w.calm();
    w.unreachable("team", PASSWORD);
    w.run(&["--daily"]);
    assert_eq!(w.run(&["nudge"]).out, "team-handbook could not be updated. skills-update last\n");
    w.calm();
    w.run(&["--daily"]);
    assert_eq!(w.run(&["nudge"]).out, "");
}

/// Writes the notes of the last run as if it had been some days ago.
fn days_ago(w: &World, days: i64) {
    let file = w.state().join("state.json");
    let mut state: serde_json::Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    for key in ["when", "full"] {
        state[key] = json!(state[key].as_i64().unwrap() - days * 86_400);
    }
    for day in state["days"].as_array_mut().unwrap() {
        day["day"] = json!(day["day"].as_i64().unwrap() - days);
    }
    for skill in state["skills"].as_array_mut().unwrap() {
        skill["at"] = json!(skill["at"].as_i64().unwrap() - days * 86_400);
    }
    fs::write(file, state.to_string()).unwrap();
}

#[test]
fn three_bad_days_in_a_row_need_you() {
    let w = World::new("empty");
    w.add("gemini", "map-maker", "1.0.0", "2.0.0");
    w.unreachable("map-maker", "connect ETIMEDOUT 203.0.113.7:443");
    for _ in 0..2 {
        w.run(&["--daily"]);
        w.run(&["--daily"]);
        assert_eq!(w.run(&["nudge"]).out, "");
        days_ago(&w, 1);
    }
    w.run(&["--daily"]);
    assert_eq!(w.run(&["nudge"]).out, "map-maker could not be updated. skills-update last\n");
    assert!(w.run(&["last"]).out.contains("It has failed 3 days in a row."));
}

#[test]
fn a_daily_run_that_stopped_is_said() {
    let w = World::new("empty");
    w.add("claude", "data/sql-coach", "1.0.0", "1.0.0");
    w.run(&["--daily"]);
    let on = w.run(&["daily", "9:30"]);
    assert_eq!(on.code, Some(0), "{}", on.err);
    days_ago(&w, 5);
    assert_eq!(w.run(&["nudge"]).out, "Your skills have not updated for 5 days. skills-update last\n");
    let last = w.run(&["last"]).out;
    assert!(
        last.starts_with("The daily run stopped 5 days ago\n  It is switched on, but did not run to its end. skills-update daily 09:30\n"),
        "{last}"
    );
    let plist = w.home("Library/LaunchAgents/local.skills-update.daily.plist");
    let text = fs::read_to_string(&plist).unwrap();
    fs::write(&plist, text.replace(env!("CARGO_BIN_EXE_skills-update"), "/gone/skills-update")).unwrap();
    assert!(w.run(&["last"]).out.contains("The program it starts was moved."));
}

#[test]
fn the_daily_run_is_switched_on_and_off() {
    let w = World::new("empty");
    let plist = w.home("Library/LaunchAgents/local.skills-update.daily.plist");
    let on = w.run(&["daily"]);
    assert!(on.code == Some(0) && on.out.starts_with("Runs every day at 10:00\n"), "{}{}", on.out, on.err);
    let text = fs::read_to_string(&plist).unwrap();
    assert!(
        text.contains(env!("CARGO_BIN_EXE_skills-update")) && text.contains("<integer>10</integer>") && !text.contains("node"),
        "{text}"
    );
    assert_eq!(w.run(&["daily", "8:30", "--json"]).json()["at"], "08:30");
    assert_eq!(w.run(&["daily", "--json"]).json()["on"], true);
    for wrong in ["25:00", "+8:+5", "8:5", "8"] {
        assert_eq!(w.run(&["daily", wrong]).code, Some(2), "{wrong}");
    }
    assert_eq!(w.run(&["daily", "off"]).out, "Off. It runs only when you ask.\n");
    assert!(!plist.exists() && w.run(&["daily", "--json"]).json()["on"] == false);
}

/// The job of the program before this one would update the same skills.
#[test]
fn the_older_daily_job_goes_first() {
    let w = World::new("empty");
    fs::create_dir_all(w.home("Library/LaunchAgents")).unwrap();
    fs::write(w.home("Library/LaunchAgents/local.skills-update.plist"), "").unwrap();
    fs::write(w.dir.join("world/scheduled"), "").unwrap();
    let said = w.run(&["daily", "10:00"]);
    assert_eq!(said.code, Some(1));
    assert!(said.err.contains("launchctl bootout gui/"), "{}", said.err);
    assert!(!w.home("Library/LaunchAgents/local.skills-update.daily.plist").exists());
}

#[test]
fn a_daily_run_that_cannot_be_switched_on_keeps_the_one_before() {
    let w = World::new("empty");
    w.run(&["daily", "9:00"]);
    w.rule("launchctl bootstrap => exit 5");
    let said = w.run(&["daily", "11:00"]);
    assert_eq!(said.code, Some(1), "{}", said.out);
    assert_eq!(w.run(&["daily", "--json"]).json()["at"], "09:00");
}

#[test]
fn one_skill_in_full() {
    let w = World::one_of_each();
    w.rule("gemini => fail connect ETIMEDOUT 203.0.113.7:443");
    w.run(&["--json"]);
    let good = w.run(&["show", "sql-coach"]).out;
    assert!(
        good.contains("sql-coach  Claude Code")
            && good.contains("1.0.0 → 2.0.0")
            && good.contains("-Version 1.0.0")
            && good.contains("+Version 2.0.0"),
        "{good}"
    );
    let bad = w.run(&["show", "map-maker"]).out;
    assert!(
        bad.contains("Failed Its server did not answer.")
            && bad.contains("ETIMEDOUT")
            && bad.contains("gemini extensions update map-maker"),
        "{bad}"
    );
    assert_eq!(w.run(&["show", "map-maker", "--json"]).json()[0]["state"], "failed");
    assert_eq!(w.run(&["show"]).code, Some(2));
    assert!(w.run(&["all"]).out.contains("Gemini CLI\n  map-maker"));
    assert_eq!(w.run(&["all", "--json"]).json().as_array().unwrap().len(), 6);
}

/// A file or another program gets no colors and no cut names.
#[test]
fn a_pipe_gets_plain_text() {
    let w = World::new("empty");
    let long = "a-skill-with-a-name-that-somebody-made-much-longer-than-any-screen-is-wide-so-it-is-cut";
    w.add("claude", &format!("data/{long}"), "1.0.0", "2.0.0");
    let said = w.run(&[]);
    assert!(said.out.contains(long) && !said.out.contains('\u{1b}') && !said.err.contains('\u{1b}'), "{}", said.out);
    assert!(w.run(&["help"]).out.contains("skills-update daily off"));
    assert!(w.run(&["help", "--json"]).json().as_array().unwrap().len() > 5);
    assert_eq!(w.run(&["--nonsense"]).code, Some(2));
    assert!(w.run(&["lst"]).err.contains("Did you mean skills-update last?"));
    assert!(w.run(&["rel"]).err.contains("skills-update all lists them."), "too far from anything");
}

/// Notes that cannot be read are as good as none. Nothing is lost with them.
#[test]
fn broken_notes_do_not_stop_a_run() {
    let w = World::one_of_each();
    fs::create_dir_all(w.state()).unwrap();
    fs::write(w.state().join("state.json"), "{\"skills\": [{").unwrap();
    let said = w.run(&["--json"]);
    assert_eq!((said.code, said.names("updated").len()), (Some(0), 6));
}

/// When a tool's list has a shape nobody has seen, that is a failure and not an empty list.
#[test]
fn a_list_that_cannot_be_read_is_a_failure() {
    for (tool, name) in [("claude plugin list", "Claude Code plugins"), ("codex plugin marketplace list", "Codex plugins")] {
        let w = World::one_of_each();
        w.rule(&format!("{tool} => fail not now"));
        let said = w.run(&["--json"]);
        assert_eq!((said.names("failed"), said.names("updated").len()), (vec![name.to_string()], 5), "{}", said.out);
        w.calm();
        w.run(&["--json"]);
        w.rule(&format!("{tool} => fail not now"));
        let skill = if tool.starts_with("claude") { "sql-coach" } else { "shell-safety" };
        assert_eq!(w.run(&[skill, "--json"]).names("failed"), [skill]);
        assert_eq!(w.run(&["map-maker", "--json"]).code, Some(0));
    }
}

fn edit(w: &World, skill: &str) {
    fs::write(w.home(skill).join("guide/a.md"), "my own words\nVersion 1.0.0\n").unwrap();
}

#[track_caller]
fn still_mine(w: &World, skill: &str) {
    assert!(fs::read_to_string(w.home(skill).join("guide/a.md")).unwrap().contains("my own words"), "the edit in {skill} is lost");
}

/// Puts a newer version at the source of a skill that `skills` or `gh` installed.
fn newer(w: &World, source: &str) {
    let dir = w.dir.join("world/newest").join(source);
    for f in ["SKILL.md", "guide/a.md", "guide/b.md", "run-1.0.0.sh"] {
        let text = fs::read_to_string(dir.join(f)).unwrap().replace("Version 1.0.0", "Version 2.0.0");
        fs::remove_file(dir.join(f)).unwrap();
        fs::write(dir.join(f.replace("1.0.0", "2.0.0")), text).unwrap();
    }
}

/// A run in which a skill could not be looked at must not forget what it looked like before.
#[test]
fn an_edit_is_remembered_through_a_run_without_its_tool() {
    let w = World::new("empty");
    w.add("gh", ".claude/skills/colour-check", "1.0.0", "1.0.0");
    w.add("skills", "type-hints", "1.0.0", "1.0.0");
    w.run(&["--json"]);
    let (gh, pnpm, npx) = (w.dir.join("bin/gh"), w.dir.join("bin/pnpm"), w.dir.join("bin/npx"));
    for tool in [&gh, &pnpm, &npx] {
        fs::rename(tool, tool.with_extension("away")).unwrap();
    }
    w.run(&["--json"]);
    let list = w.home(".agents/.skill-lock.json");
    let whole = fs::read_to_string(&list).unwrap();
    fs::write(&list, &whole[..40]).unwrap();
    w.run(&["--json"]);
    fs::write(&list, whole).unwrap();
    for skill in [".claude/skills/colour-check", ".agents/skills/type-hints"] {
        edit(&w, skill);
    }
    newer(&w, "gh/made-up/skills/colour-check");
    newer(&w, "skills/type-hints");
    for tool in [&gh, &pnpm, &npx] {
        fs::rename(tool.with_extension("away"), tool).unwrap();
    }
    let said = w.run(&["--json"]);
    still_mine(&w, ".claude/skills/colour-check");
    still_mine(&w, ".agents/skills/type-hints");
    assert_eq!(said.names("skipped").len(), 2, "{}", said.out);
}

/// The skills program can have put a real folder at more than one agent. An edit counts in each of them.
#[test]
fn an_edit_in_the_second_folder_of_a_skill_stays() {
    let w = World::new("empty");
    w.add("skills", "type-hints", "1.0.0", "1.0.0");
    let second = w.home(".claude/skills/type-hints");
    fs::create_dir_all(second.parent().unwrap()).unwrap();
    std::process::Command::new("/bin/cp").arg("-pPR").arg(w.home(".agents/skills/type-hints")).arg(&second).status().unwrap();
    w.run(&["--json"]);
    edit(&w, ".claude/skills/type-hints");
    newer(&w, "skills/type-hints");
    let said = w.run(&["--json"]);
    still_mine(&w, ".claude/skills/type-hints");
    assert_eq!(said.names("skipped"), ["type-hints"], "{}", said.out);
}

/// A skill that is a link to a folder of the person's own. Updating would put a new folder in place of the link.
#[test]
fn a_skill_that_is_a_link_to_your_own_folder_stays() {
    let w = World::new("empty");
    w.add("skills", "type-hints", "1.0.0", "2.0.0");
    let (link, own) = (w.home(".agents/skills/type-hints"), w.home("dotfiles/type-hints"));
    fs::create_dir_all(own.parent().unwrap()).unwrap();
    fs::rename(&link, &own).unwrap();
    std::os::unix::fs::symlink("../../dotfiles/type-hints", &link).unwrap();
    for _ in 0..2 {
        let said = w.run(&["--json"]);
        assert_eq!((said.code, said.names("skipped")), (Some(0), vec!["type-hints".to_string()]), "{}", said.out);
        assert!(said.out.contains("link") && fs::symlink_metadata(&link).unwrap().is_symlink() && own.join("SKILL.md").exists());
    }
}

/// A folder without write permission or a file locked in the Finder must not get in the way of any later run.
#[test]
fn a_locked_file_stops_only_its_own_skill() {
    let w = World::new("empty");
    for name in ["colour-check", "page-speed"] {
        w.add("gh", &format!(".claude/skills/{name}"), "one", "two");
    }
    w.add("clone", ".codex/skills/tidy-tests", "one", "two");
    w.add("skills", "type-hints", "one", "two");
    let closed = [w.home(".claude/skills/page-speed/guide"), w.home(".agents/skills/type-hints/guide")];
    for dir in &closed {
        fs::set_permissions(dir, fs::Permissions::from_mode(0o555)).unwrap();
    }
    let file = w.home(".codex/skills/tidy-tests/guide/a.md");
    let flag = |f: &str| assert!(std::process::Command::new("/usr/bin/chflags").arg(f).arg(&file).status().unwrap().success());
    flag("uchg");
    for _ in 0..2 {
        let said = w.run(&["--json"]);
        w.nothing_left(&said.out);
        assert!(!said.out.contains("cut off") && !said.names("failed").contains(&"colour-check".to_string()), "{}", said.out);
        assert!(said.names("failed").contains(&"type-hints".to_string()), "{}", said.out);
    }
    assert_eq!((w.disk()["colour-check"].as_str(), w.disk()["type-hints"].as_str()), ("two", "one"));
    flag("nouchg");
    for dir in &closed {
        if dir.exists() {
            fs::set_permissions(dir, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    w.all_whole("locked files");
}

/// launchd gives the daily run none of the settings of a terminal, so it uses the ones of the last run in one.
#[test]
fn the_daily_run_finds_what_a_terminal_finds() {
    let w = World::new("empty");
    w.add("skills", "type-hints", "1.0.0", "1.0.0");
    let own = w.home("own-state");
    fs::create_dir_all(own.join("skills")).unwrap();
    fs::rename(w.home(".agents/.skill-lock.json"), own.join("skills/.skill-lock.json")).unwrap();
    let set = [("XDG_STATE_HOME", own.to_str().unwrap())];
    assert_eq!(w.run_with(&["--json"], &set).json()["unchanged"], 1);
    newer(&w, "skills/type-hints");
    w.run(&["--daily"]);
    let last = w.run_with(&["last", "--json"], &set);
    assert_eq!(last.names("updated"), ["type-hints"], "{}", last.out);
}

/// Both runs have to use the same lock, whatever a terminal has set.
#[test]
fn two_runs_take_turns_whatever_the_terminal_has_set() {
    let w = World::one_of_each();
    w.rule("claude plugin list => slow 600");
    std::thread::scope(|s| {
        let daily = s.spawn(|| w.run(&["--daily"]));
        std::thread::sleep(Duration::from_millis(250));
        let by_hand = w.run_with(&["--json"], &[("XDG_STATE_HOME", w.home("own").to_str().unwrap())]);
        assert!(by_hand.err.contains("Another update is running"), "{}", by_hand.err);
        daily.join().unwrap();
    });
}

/// "It has been put back" is said only when that is so.
#[test]
fn what_could_not_be_put_back_is_said() {
    let w = World::new("empty");
    w.add("gemini", "map-maker", "1.0.0", "2.0.0");
    let above = w.home(".gemini/extensions");
    w.rule("gemini => both-at 4");
    w.run(&["--json"]);
    fs::set_permissions(&above, fs::Permissions::from_mode(0o555)).unwrap();
    let (last, json, nudge) = (w.run(&["last"]), w.run(&["last", "--json"]), w.run(&["nudge"]));
    fs::set_permissions(&above, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        last.code == Some(1) && !last.out.contains("has been put back") && last.out.contains("map-maker could not be put back"),
        "{}",
        last.out
    );
    assert_eq!((json.code, json.names("notPutBack")), (Some(1), vec!["map-maker".to_string()]), "{}", json.out);
    assert!(nudge.out.contains("map-maker could not be put back"), "{}", nudge.out);
    let last = w.run(&["last"]);
    assert!(last.out.contains("has been put back"), "{}", last.out);
    w.all_whole("put back later");
}

/// A list that is there and cannot be read hides skills. That is a failure, not "nothing new".
#[test]
fn a_damaged_list_is_a_failure() {
    for (file, name) in [
        (".agents/.skill-lock.json", "type-hints"),
        (".gemini/extensions/map-maker/gemini-extension.json", "map-maker"),
        (".claude/plugins/installed_plugins.json", "sql-coach"),
    ] {
        let w = World::one_of_each();
        w.run(&["--json"]);
        for half in [40, 0] {
            let whole = fs::read_to_string(w.home(file)).unwrap();
            fs::write(w.home(file), &whole[..half.min(whole.len() - 1)]).unwrap();
            let said = w.run(&["--json"]);
            let by_name = w.run(&[name, "--json"]);
            fs::write(w.home(file), whole).unwrap();
            assert!(said.code == Some(1) && !said.names("failed").is_empty(), "{file}: {}", said.out);
            assert!(by_name.code == Some(1) && !by_name.names("failed").is_empty(), "{file}: {}", by_name.out);
        }
        assert_eq!(w.run(&["--json"]).code, Some(0), "{file}");
    }
}

/// gh said how many updates there are and then broke off.
#[test]
fn a_plan_is_not_a_result() {
    let w = World::new("empty");
    for name in ["colour-check", "page-speed"] {
        w.add("gh", &format!(".claude/skills/{name}"), "one", "two");
    }
    w.rule("gh => plan-then connect ETIMEDOUT 203.0.113.7:443");
    let said = w.run(&["--json"]);
    assert_eq!((said.names("failed").len(), said.json()["unchanged"].clone()), (2, json!(0)), "{}", said.out);
}

/// One skill gh cannot use is the problem of that skill only, and the reason given is its own.
#[test]
fn a_skill_gh_does_not_understand_fails_alone() {
    let w = World::new("empty");
    for name in ["colour-check", "page-speed"] {
        w.add("gh", &format!(".claude/skills/{name}"), "one", "two");
    }
    let file = w.home(".claude/skills/page-speed/SKILL.md");
    fs::write(&file, fs::read_to_string(&file).unwrap().replace("https://github.com/made-up/skills", "nowhere")).unwrap();
    let said = w.run(&["--json"]);
    assert_eq!(
        (said.names("updated"), said.names("failed")),
        (vec!["colour-check".to_string()], vec!["page-speed".to_string()]),
        "{}",
        said.out
    );
    assert!(said.json()["failed"][0]["why"].as_str().unwrap().contains("nvalid repository"), "{}", said.out);
}

#[test]
fn a_name_that_sounds_like_an_error_is_only_a_name() {
    let w = World::new("empty");
    w.add("gemini", "error-finder", "1.0.0", "2.0.0");
    assert_eq!(w.run(&["--json"]).names("updated"), ["error-finder"]);
    let again = w.run(&["--json"]);
    assert_eq!((again.code, again.json()["unchanged"].clone()), (Some(0), json!(1)), "{}", again.out);
}

/// A plugin whose source has a link that leads nowhere is as whole as its source.
#[test]
fn a_dead_link_in_a_plugin_is_not_damage() {
    let w = World::new("empty");
    w.add("claude", "data/sql-coach", "1.0.0", "1.0.0");
    for dir in [".claude/plugins/marketplaces/data/plugins/sql-coach", ".claude/plugins/cache/data/sql-coach/1.0.0"] {
        std::os::unix::fs::symlink("nowhere", w.home(dir).join("link")).unwrap();
    }
    w.rule("claude plugin marketplace update => lie");
    let said = w.run(&["--json"]);
    assert_eq!((said.names("updated"), said.json()["unchanged"].clone()), (vec![], json!(1)), "{}", said.out);
}

#[test]
fn an_error_in_what_codex_answers_is_a_failure() {
    let w = World::new("empty");
    w.add("codex", "shell-safety", "1.0.0", "2.0.0");
    w.rule("codex plugin marketplace upgrade => errors git fetch failed: could not resolve host: example.test");
    let said = w.run(&["--json"]);
    assert_eq!(
        (said.names("failed"), said.json()["failed"][0]["why"].as_str()),
        (vec!["shell-safety".to_string()], Some("Its server could not be found.")),
        "{}",
        said.out
    );
}

/// Two marketplaces can have a plugin of the same name.
#[test]
fn plugins_with_the_same_name_are_told_apart() {
    let w = World::new("empty");
    w.add("claude", "data/sql-coach", "1.0.0", "2.0.0");
    w.add("claude", "team/sql-coach", "1.0.0", "2.0.0");
    w.unreachable("team", PASSWORD);
    for args in [&["--json"][..], &["sql-coach", "--json"], &["sql-coach@team", "--json"]] {
        let said = w.run(args);
        assert_eq!(said.names("failed"), ["sql-coach@team"], "{args:?}: {}", said.out);
    }
    let last = w.run(&["last", "--json"]);
    assert_eq!(
        (last.names("failed"), w.run(&["all", "--json"]).json().as_array().unwrap().len()),
        (vec!["sql-coach@team".to_string()], 2),
        "{}",
        last.out
    );
}

/// The author took the last change back, or wrote the history anew. Nobody here did anything, so nobody has to act.
#[test]
fn a_source_that_was_rewritten() {
    let (clone, origin) = (".codex/skills/tidy-tests", "world/origin/tidy-tests");
    let w = World::new("empty");
    w.add("clone", clone, "1.0.0", "2.0.0");
    assert_eq!(w.run(&["--json"]).names("updated"), ["tidy-tests"]);
    w.git(origin, &["reset", "-q", "--hard", "HEAD~1"]);
    for _ in 0..2 {
        let said = w.run(&["--json"]);
        assert_eq!(
            (said.code, said.json()["unchanged"].clone(), w.disk()["tidy-tests"].as_str()),
            (Some(0), json!(1), "2.0.0"),
            "{}",
            said.out
        );
    }
    fs::write(w.dir.join(origin).join("guide/b.md"), "Version 1.0.0\nmore\n").unwrap();
    w.git(origin, &["commit", "-qam", "other"]);
    let said = w.run(&["--json"]);
    assert_eq!((said.names("updated"), w.disk()["tidy-tests"].as_str()), (vec!["tidy-tests".to_string()], "1.0.0"), "{}", said.out);
    // With a commit of the person's own on top, it is theirs to sort out.
    w.git(&format!("home/{clone}"), &["commit", "-q", "--allow-empty", "-m", "mine"]);
    fs::write(w.dir.join(origin).join("guide/b.md"), "Version 1.0.0\nstill more\n").unwrap();
    w.git(origin, &["commit", "-qa", "--amend", "-m", "again"]);
    let said = w.run(&["--json"]);
    assert_eq!(said.json()["failed"][0]["why"], "You and its source both changed it.", "{}", said.out);
}

/// The Finder leaves a file in every folder it shows.
#[test]
fn a_note_of_the_finder_is_not_a_cut_off_run() {
    let w = World::one_of_each();
    w.run(&["--json"]);
    fs::write(w.state().join("open/.DS_Store"), "x").unwrap();
    assert_eq!(w.run(&["--json"]).code, Some(0));
}

#[test]
fn names_that_are_nearly_the_same() {
    let w = World::new("empty");
    w.add("skills", "next.js", "one", "two");
    w.add("skills", "next_js", "one", "two");
    let long = "a".repeat(248);
    w.add("clone", &format!(".codex/skills/{long}"), "one", "two");
    let said = w.run(&["--json"]);
    assert_eq!((said.code, said.names("updated").len()), (Some(0), 3), "{}", said.out);
}

#[test]
fn one_right_name_and_one_wrong() {
    let w = World::one_of_each();
    let said = w.run(&["sql-coach", "typo"]);
    assert!(
        said.code == Some(2)
            && said.out.contains("sql-coach")
            && said.out.contains("1.0.0 → 2.0.0")
            && said.err.contains("No skill is called typo"),
        "{}{}",
        said.out,
        said.err
    );
    let said = w.run(&["map-maker", "typo", "--json"]);
    assert_eq!((said.names("updated"), said.json()["unknown"].clone()), (vec!["map-maker".to_string()], json!(["typo"])), "{}", said.out);
}

/// Before the first run nothing is known by name. When a tool cannot say what it has, that is the news.
#[test]
fn a_name_that_could_be_on_a_list_nobody_can_read() {
    let w = World::one_of_each();
    w.rule("claude plugin list => fail not now");
    let said = w.run(&["sql-coach", "--json"]);
    assert_eq!((said.code, said.names("failed")), (Some(1), vec!["Claude Code plugins".to_string()]), "{}", said.out);
}

/// What is in a skill comes from strangers, so it must not be able to steer the terminal.
#[test]
fn nothing_in_a_skill_can_steer_the_terminal() {
    let w = World::new("empty");
    w.add("gemini", "map-maker", "1.0.0", "2.0.0");
    let new = w.dir.join("world/newest/gemini/map-maker/guide/a.md");
    fs::write(&new, "Version 2.0.0\n\u{1b}]0;owned\u{7}\u{1b}[2Jhello\n").unwrap();
    w.run(&[]);
    let shown = w.run(&["show", "map-maker"]).out;
    assert!(shown.contains("hello") && !shown.contains('\u{1b}') && !shown.contains('\u{7}'), "{shown:?}");
}

/// The list of the skills program can name a folder that has become a clone since. Git looks after it now.
#[test]
fn a_clone_is_counted_once() {
    let w = World::new("empty");
    w.add("skills", "type-hints", "one", "one");
    fs::remove_dir_all(w.home(".agents/skills/type-hints")).unwrap();
    w.add("clone", ".agents/skills/type-hints", "one", "one");
    let said = w.run(&["--json"]);
    assert_eq!((said.json()["unchanged"].clone(), said.names("skipped").len()), (json!(1), 0), "{}", said.out);
}
