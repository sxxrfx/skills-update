//! The answer never says "fine" about something that failed or was never tried, and says what to do in one screen.
use super::{World, stand_ins::Host};
use serde_json::json;

const PASSWORD: &str =
    "Failed to clone marketplace repository: fatal: could not read Username for 'https://github.com': terminal prompts disabled";
const AWAY: &str = "connect ETIMEDOUT 203.0.113.7:443";
const COLOUR: (&str, &str) = ("gh", ".claude/skills/colour-check");
const PAGE: (&str, &str) = ("gh", ".claude/skills/page-speed");
const REVIEW: (&str, &str) = ("gh", ".claude/skills/review-notes");
const COACH: (&str, &str) = ("claude", "data/sql-coach");
const HANDBOOK: (&str, &str) = ("claude", "team/team-handbook");
const MAPS: (&str, &str) = ("gemini", "map-maker");
const SHELL: (&str, &str) = ("codex", "shell-safety");
const TIDY: (&str, &str) = ("clone", ".codex/skills/tidy-tests");
const HINTS: (&str, &str) = ("skills", "type-hints");
const STATE: &str = "home/.local/state/skills-update/state.json";
const PLIST: &str = "home/Library/LaunchAgents/local.skills-update.daily.plist";

#[test]
fn a_usual_day() {
    let w = World::new("usual");
    let said = w.run(&["--json"]);
    assert_eq!(said.counts(), (Some(1), [3, 14, 1, 2]));
    assert_eq!(said.names("updated"), ["release-notes", "sql-coach", "tidy-tests"]);
    assert_eq!(said.names("skipped"), ["my-notes"]);
    assert_eq!(said.names("failed"), ["team-handbook", "map-maker"], "what needs the person comes first");
    let all = w.run(&["all", "--json"]).json();
    let all: Vec<&str> = all.as_array().unwrap().iter().map(|r| r["name"].as_str().unwrap()).collect();
    assert!(all.len() == 20 && all.is_sorted(), "{all:?}");
    let disk = w.disk();
    assert_eq!((disk["sql-coach"].as_str(), disk["tidy-tests"].as_str(), disk["team-handbook"].as_str()), ("1.5.0", "two", "3.2.0"));
    w.still_mine(".claude/skills/my-notes", "a usual day");
    w.nothing_left("a usual day");
}

/// Plugins that are part of Claude Code have ids ending in `@builtin` and no source.
#[test]
fn built_in_plugins_are_not_failures() {
    let w = World::with(&[COACH], "1.0.0", "1.0.0");
    let said = w.run(&["--json"]);
    assert_eq!(said.counts(), (Some(0), [0, 1, 0, 0]));
    assert!(!said.out.contains("builtin") && !said.out.contains("part-of-claude"), "{}", said.out);
    assert!(!w.0.calls().iter().any(|c| c.contains("builtin")), "{:?}", w.0.calls());
}

/// Claude says "already up to date" about a plugin whose marketplace it could not refresh.
#[test]
fn a_plugin_is_not_fine_when_its_marketplace_was_not_reached() {
    let w = World::with(&[COACH], "1.0.0", "2.0.0");
    w.add(HANDBOOK.0, HANDBOOK.1, "1.0.0", "1.0.0");
    w.unreachable("team", PASSWORD);
    let said = w.run(&["--json"]);
    assert_eq!((said.names("updated"), said.names("failed")), (vec!["sql-coach".to_string()], vec!["team-handbook".to_string()]));
    let why = &said.json()["failed"][0];
    assert_eq!(
        (&why["why"], &why["fix"], &why["needsYou"]),
        (&json!("GitHub asked for a password."), &json!("gh auth login"), &json!(true))
    );
    assert!(!w.0.calls().iter().any(|c| c.contains("plugin update team-handbook")));
}

/// Gemini CLI ends with 0 and says "already up to date" when it could not look.
#[test]
fn an_extension_is_not_fine_when_the_check_failed() {
    let w = World::with(&[MAPS], "1.0.0", "2.0.0");
    w.unreachable("map-maker", AWAY);
    assert_eq!(w.run(&["--json"]).names("failed"), ["map-maker"]);
}

/// gh names one skill of a repository it cannot reach, and is silent about the others.
#[test]
fn every_skill_of_a_lost_repository_fails() {
    let w = World::with(&[COLOUR, PAGE, REVIEW], "one", "two");
    w.unreachable("made-up/skills", "HTTP 404: Not Found (https://api.github.com/repos/made-up/skills)");
    let said = w.run(&["--json"]);
    assert_eq!(said.names("failed").len(), 3);
    assert!(said.json()["failed"].as_array().unwrap().iter().all(|f| f["needsYou"] == true));
}

#[test]
fn one_broken_skill_does_not_stop_its_neighbours() {
    let w = World::with(&[COLOUR, PAGE, REVIEW], "one", "two");
    w.put("world/breaks/page-speed", "");
    let said = w.run(&["--json"]);
    assert_eq!((said.names("updated").len(), said.names("failed")), (2, vec!["page-speed".to_string()]));
    let disk = w.disk();
    assert_eq!((disk["page-speed"].as_str(), disk["review-notes"].as_str()), ("one", "two"));
}

/// A folder that cannot be read cannot be copied, so it is left alone. The others go on.
#[test]
fn a_skill_that_cannot_be_copied_is_left_alone() {
    let w = World::with(&[COLOUR, PAGE], "one", "two");
    w.mode("home/.claude/skills/page-speed/guide", 0);
    let said = w.run(&["--json"]);
    w.mode("home/.claude/skills/page-speed/guide", 0o755);
    assert_eq!((said.names("updated"), said.names("failed")), (vec!["colour-check".to_string()], vec!["page-speed".to_string()]));
    assert_eq!(w.disk()["page-speed"], "one");
    w.nothing_left("a folder without permission");
}

/// "Updated" with nothing new on the disk is a failure, whoever says it.
#[test]
fn a_tool_that_only_says_so_is_not_believed() {
    for (skill, rule) in [(COACH, "claude plugin update"), (COACH, "claude plugin marketplace update")] {
        let w = World::with(&[skill], "1.0.0", "2.0.0");
        w.rule(&format!("{rule} => lie"));
        let said = w.run(&["--json"]);
        if rule.ends_with("plugin update") {
            assert_eq!(said.names("failed"), ["sql-coach"]);
            assert!(said.out.contains("nothing changed on the disk"), "{}", said.out);
        } else {
            assert_eq!(said.counts().1, [0, 1, 0, 0], "{}", said.out);
        }
        w.all_are("1.0.0", rule);
    }
}

/// Exit codes and warnings mean nothing by themselves: here a tool ends with 7 and warns, and still did its work.
#[test]
fn the_result_counts_and_not_the_exit_code() {
    let w = World::with(&[COACH], "1.0.0", "2.0.0");
    w.rule("claude plugin update => exit 7");
    let said = w.run(&["--json"]);
    assert_eq!((said.code, said.names("updated")), (Some(0), vec!["sql-coach".to_string()]));
}

/// An update that was cut off leaves half a version folder, and Claude takes it as it is.
#[test]
fn half_a_plugin_is_filled_in() {
    let w = World::with(&[COACH], "1.0.0", "2.0.0");
    w.put("home/.claude/plugins/cache/data/sql-coach/2.0.0/skills/sql-coach/SKILL.md", "---\nna");
    assert_eq!(w.run(&["--json"]).names("updated"), ["sql-coach"]);
    w.all_are("2.0.0", "half a plugin");
}

#[test]
fn a_damaged_plugin_without_an_update_is_repaired() {
    let w = World::with(&[COACH], "1.0.0", "1.0.0");
    w.run(&["--json"]);
    w.drop("home/.claude/plugins/cache/data/sql-coach/1.0.0/skills/sql-coach/SKILL.md");
    assert_eq!(w.run(&["--json"]).json()["updated"][0]["from"], "damaged");
    w.all_are("1.0.0", "a damaged plugin");
}

/// A plugin whose source has a link that leads nowhere is as whole as its source.
#[test]
fn a_dead_link_in_a_plugin_is_not_damage() {
    let w = World::with(&[COACH], "1.0.0", "1.0.0");
    for dir in ["marketplaces/data/plugins/sql-coach", "cache/data/sql-coach/1.0.0"] {
        w.link("nowhere", &format!("home/.claude/plugins/{dir}/link"));
    }
    w.rule("claude plugin marketplace update => lie");
    assert_eq!(w.run(&["--json"]).counts().1, [0, 1, 0, 0]);
}

/// Two marketplaces can have a plugin of the same name.
#[test]
fn plugins_with_the_same_name_are_told_apart() {
    let w = World::with(&[COACH, ("claude", "team/sql-coach")], "1.0.0", "2.0.0");
    w.unreachable("team", PASSWORD);
    for args in [&["--json"][..], &["sql-coach", "--json"], &["sql-coach@team", "--json"]] {
        let said = w.run(args);
        assert_eq!(said.names("failed"), ["sql-coach@team"], "{args:?}: {}", said.out);
    }
    assert_eq!(w.run(&["last", "--json"]).names("failed"), ["sql-coach@team"]);
    assert_eq!(w.run(&["all", "--json"]).json().as_array().unwrap().len(), 2);
}

#[test]
fn your_own_edits_stay() {
    let w = World::one_of_each();
    w.run(&["--json"]);
    let mine = [COLOUR.1, ".agents/skills/type-hints", TIDY.1];
    mine.iter().for_each(|skill| w.edit(skill));
    for _ in 0..2 {
        let said = w.run(&["--json"]);
        assert_eq!(said.counts(), (Some(0), [0, 3, 3, 0]), "{}", said.out);
        mine.iter().for_each(|skill| w.still_mine(skill, &said.out));
    }
}

/// A run in which a skill could not be looked at must not forget what it looked like before.
#[test]
fn an_edit_is_remembered_through_a_run_without_its_tool() {
    let w = World::with(&[COLOUR, HINTS], "1.0.0", "1.0.0");
    let list = "home/.agents/.skill-lock.json";
    w.run(&["--json"]);
    let tools = ["gh", "pnpm", "npx"].map(|t| (format!("bin/{t}"), format!("away/{t}")));
    tools.iter().for_each(|(tool, away)| w.rename(tool, away));
    w.run(&["--json"]);
    let whole = w.text(list);
    w.put(list, &whole[..40]);
    w.run(&["--json"]);
    w.put(list, &whole);
    let mine = [COLOUR.1, ".agents/skills/type-hints"];
    mine.iter().for_each(|skill| w.edit(skill));
    w.newer("gh/made-up/skills/colour-check");
    w.newer("skills/type-hints");
    tools.iter().for_each(|(tool, away)| w.rename(away, tool));
    let said = w.run(&["--json"]);
    mine.iter().for_each(|skill| w.still_mine(skill, &said.out));
    assert_eq!(said.names("skipped").len(), 2, "{}", said.out);
}

/// The skills program can have put a real folder at more than one agent. An edit counts in each of them.
#[test]
fn an_edit_in_the_second_folder_of_a_skill_stays() {
    let w = World::with(&[HINTS], "1.0.0", "1.0.0");
    w.copy("home/.agents/skills/type-hints", "home/.claude/skills/type-hints");
    w.run(&["--json"]);
    w.edit(".claude/skills/type-hints");
    w.newer("skills/type-hints");
    let said = w.run(&["--json"]);
    w.still_mine(".claude/skills/type-hints", &said.out);
    assert_eq!(said.names("skipped"), ["type-hints"]);
}

/// A skill that is a link to a folder of the person's own. Updating would put a new folder in place of the link.
#[test]
fn a_skill_that_is_a_link_to_your_own_folder_stays() {
    let w = World::with(&[HINTS], "1.0.0", "2.0.0");
    w.rename("home/.agents/skills/type-hints", "home/dotfiles/type-hints");
    w.link("../../dotfiles/type-hints", "home/.agents/skills/type-hints");
    for _ in 0..2 {
        let said = w.run(&["--json"]);
        assert_eq!((said.code, said.names("skipped")), (Some(0), vec!["type-hints".to_string()]), "{}", said.out);
        assert!(said.out.contains("link") && w.is_link("home/.agents/skills/type-hints"));
        assert!(w.text("home/dotfiles/type-hints/SKILL.md").contains("Version 1.0.0"));
    }
}

/// An editor or a prompt may have left its lock in the clone just when it was copied.
#[test]
fn a_clone_someone_is_looking_at_is_updated() {
    let w = World::with(&[TIDY], "1.0.0", "2.0.0");
    w.put("home/.codex/skills/tidy-tests/.git/index.lock", "");
    assert_eq!(w.run(&["--json"]).names("updated"), ["tidy-tests"]);
    w.all_are("2.0.0", "a clone with a lock in it");
}

/// The author took the last change back, or wrote the history anew. Nobody here did anything, so nobody has to act.
#[test]
fn a_source_that_was_rewritten() {
    let origin = "world/origin/tidy-tests";
    let w = World::with(&[TIDY], "1.0.0", "2.0.0");
    assert_eq!(w.run(&["--json"]).names("updated"), ["tidy-tests"]);
    w.git(origin, &["reset", "-q", "--hard", "HEAD~1"]);
    for _ in 0..2 {
        assert_eq!(w.run(&["--json"]).counts(), (Some(0), [0, 1, 0, 0]));
        w.all_are("2.0.0", "the source went back");
    }
    w.put(&format!("{origin}/guide/b.md"), "Version 1.0.0\nmore\n");
    w.git(origin, &["commit", "-qam", "other"]);
    assert_eq!(w.run(&["--json"]).names("updated"), ["tidy-tests"]);
    w.all_are("1.0.0", "the source went another way");
    // With a commit of the person's own on top, it is theirs to sort out.
    w.git("home/.codex/skills/tidy-tests", &["commit", "-q", "--allow-empty", "-m", "mine"]);
    w.put(&format!("{origin}/guide/b.md"), "Version 1.0.0\nstill more\n");
    w.git(origin, &["commit", "-qa", "--amend", "-m", "again"]);
    let said = w.run(&["--json"]);
    assert_eq!(said.json()["failed"][0]["why"], "You and its source both changed it.", "{}", said.out);
}

/// A clone without a source, one whose branch is gone, and one that keeps its files somewhere else.
#[test]
fn clones_that_cannot_be_followed_are_not_called_fine() {
    let change = |key: &str, value: serde_json::Value, at: &str| {
        let w = World::with(&[TIDY], "1.0.0", "2.0.0");
        let file = format!("{at}/.git/made-up");
        let mut all: serde_json::Value = serde_json::from_str(&w.text(&file)).unwrap();
        all[key] = value;
        w.put(&file, &all.to_string());
        let said = w.run(&["--json"]);
        w.all_are("1.0.0", key);
        w.nothing_left(key);
        said
    };
    let clone = "home/.codex/skills/tidy-tests";
    assert_eq!(change("seen", json!(null), clone).json()["skipped"][0]["why"], "It has no source to update from.");
    assert_eq!(
        change("gone", json!(true), "world/origin/tidy-tests").json()["failed"][0]["why"],
        "Its source no longer has the branch main."
    );
    let elsewhere = change("elsewhere", json!("/w/home"), clone);
    assert!(elsewhere.out.contains("kept outside its folder") && elsewhere.code == Some(1), "{}", elsewhere.out);
    assert_eq!(change("origin", json!("/w/nowhere"), clone).json()["failed"][0]["needsYou"], true);
}

/// The list of the skills program can name a folder that has become a clone since. Git looks after it now.
#[test]
fn a_clone_is_counted_once() {
    let w = World::with(&[HINTS], "one", "one");
    w.drop("home/.agents/skills/type-hints");
    w.add("clone", ".agents/skills/type-hints", "one", "one");
    assert_eq!(w.run(&["--json"]).counts().1, [0, 1, 0, 0]);
}

/// A folder of skills can be one clone. What is in it is updated after it, never at the same time.
#[test]
fn a_clone_with_other_skills_in_it_goes_first() {
    for seed in 0..20 {
        let w = World::with(&[("clone", ".claude/skills")], "1.0.0", "2.0.0");
        w.add(COLOUR.0, COLOUR.1, "1.0.0", "2.0.0");
        w.git("home/.claude/skills", &["commit", "-qam", "with another one"]);
        w.0.mix(seed);
        let said = w.run(&["--json"]);
        assert!(said.code.is_some() && !said.names("updated").is_empty(), "{seed}: {}", said.out);
        w.nothing_left(&format!("{seed}"));
        assert!(!w.disk()["colour-check"].starts_with("BROKEN"), "{seed}: {:?}", w.disk());
    }
}

/// A folder without write permission or a file locked in the Finder must not get in the way of any later run.
#[test]
fn a_locked_file_stops_only_its_own_skill() {
    let w = World::with(&[COLOUR, PAGE, TIDY, HINTS], "one", "two");
    let closed = ["home/.claude/skills/page-speed/guide", "home/.agents/skills/type-hints/guide"];
    closed.iter().for_each(|dir| w.mode(dir, 0o555));
    let file = "home/.codex/skills/tidy-tests/guide/a.md";
    w.locked(file, true);
    for _ in 0..2 {
        let said = w.run(&["--json"]);
        w.nothing_left(&said.out);
        assert!(!said.out.contains("cut off") && !said.names("failed").contains(&"colour-check".to_string()), "{}", said.out);
        assert!(said.names("failed").contains(&"type-hints".to_string()), "{}", said.out);
    }
    assert_eq!((w.disk()["colour-check"].as_str(), w.disk()["type-hints"].as_str()), ("two", "one"));
    w.locked(file, false);
    closed.iter().filter(|d| w.there(d)).for_each(|dir| w.mode(dir, 0o755));
    w.all_whole("locked files");
}

/// Stopped by a person: everything is whole, and the answer says how far it was.
#[test]
fn stopping_leaves_everything_whole_and_says_how_far_it_was() {
    for (n, seed) in [(1, 0), (4, 0), (9, 1), (12, 2)] {
        let w = World::one_of_each();
        if seed > 0 {
            w.0.mix(seed);
        }
        w.rule(&format!("gemini => stop-at {n}"));
        let said = w.run(&[]);
        assert!(said.code == Some(130) && said.out.is_empty() && said.err.starts_with("Stopped. "), "{}{}", said.out, said.err);
        w.all_whole("stopped");
        w.nothing_left("stopped");
        let last = w.run(&["last", "--json"]).json();
        let not_checked = last["notChecked"].as_array().unwrap().len();
        let updated = last["updated"].as_array().unwrap().len();
        assert!(last["unchanged"] == 0 && last["failed"] == json!([]) && not_checked > 0, "{last}");
        assert!(said.err.contains(&format!("Stopped. {updated} of 6 were checked.")), "{}{last}", said.err);
        let text = w.run(&["last"]).out;
        assert!(text.contains(&format!("{not_checked} not checked, because the run was stopped.")), "{text}");
        w.calm();
        assert_eq!(w.run(&["--json"]).code, Some(0));
        w.all_are("2.0.0", "after being stopped");
    }
}

#[test]
fn a_tool_that_hangs_is_given_up() {
    let w = World::one_of_each();
    w.rule("gemini => hang");
    let said = w.run(&["--json"]);
    assert_eq!((said.names("failed"), said.names("updated").len()), (vec!["map-maker".to_string()], 5));
    assert!(said.out.contains("did not answer in time"));
}

/// Even a tool that nothing can end leaves the others alone, and is not called fine.
#[test]
fn a_tool_that_nothing_ends_is_a_failure() {
    let w = World::one_of_each();
    w.rule("gemini => unstoppable");
    let said = w.run(&["--json"]);
    assert_eq!((said.names("failed"), said.names("updated").len()), (vec!["map-maker".to_string()], 5));
    assert!(said.out.contains("left something running"), "{}", said.out);
    assert_eq!(w.disk()["map-maker"], "1.0.0");
}

#[test]
fn no_internet_is_one_message() {
    let w = World::one_of_each();
    for tool in ["claude plugin marketplace update", "codex plugin marketplace upgrade", "gemini", "gh", "pnpm", "git -C"] {
        w.rule(&format!("{tool} => fail Could not resolve host: github.com"));
    }
    let said = w.run(&[]);
    assert_eq!(said.code, Some(1));
    assert!(said.out.starts_with("No internet, so nothing was updated\nYour 6 skills are as they were."), "{}", said.out);
    assert_eq!(w.run(&["nudge"]).out, "", "no internet is not something a person has to repair");
}

#[test]
fn without_any_tool_there_is_nothing_to_do() {
    let w = World::new("empty");
    w.drop("bin");
    let said = w.run(&[]);
    assert_eq!(said.code, Some(0));
    assert!(said.out.contains("No skills to update\nNo agent such as Claude Code or Codex was found"), "{}", said.out);
}

/// A tool that disappears is a failure once. After that it is only mentioned.
#[test]
fn a_tool_that_is_gone_is_said_once() {
    let w = World::one_of_each();
    w.run(&["--json"]);
    for tool in ["gemini", "claude", "gh"] {
        w.drop(&format!("bin/{tool}"));
    }
    assert_eq!(w.run(&["--json"]).names("failed"), ["colour-check", "map-maker", "sql-coach"]);
    assert_eq!(w.run(&["--json"]).counts(), (Some(0), [0, 3, 3, 0]));
}

/// The job of the program before this one stopped whenever the Node it named was gone. Nothing here may start Node,
/// except the skills program, which needs it itself.
#[test]
fn it_does_not_need_node() {
    let w = World::one_of_each();
    w.drop("bin/pnpm");
    w.drop("bin/npx");
    assert_eq!(w.run(&["--daily"]).code, Some(1));
    let last = w.run(&["last", "--json"]);
    assert_eq!((last.names("updated").len(), last.names("failed")), (5, vec!["type-hints".to_string()]), "{}", last.out);
    assert!(last.out.contains("needs pnpm or npx"));
}

#[test]
fn npx_does_it_when_there_is_no_pnpm() {
    let w = World::with(&[HINTS], "1.0.0", "2.0.0");
    w.drop("bin/pnpm");
    assert_eq!(w.run(&["--json"]).names("updated"), ["type-hints"]);
    assert!(w.0.calls().iter().any(|c| c.starts_with("npx -y skills update type-hints")), "{:?}", w.0.calls());
}

#[test]
fn named_skills_only() {
    let w = World::one_of_each();
    assert_eq!(w.run(&["map-maker", "--json"]).names("updated"), ["map-maker"]);
    let disk = w.disk();
    assert_eq!((disk["map-maker"].as_str(), disk["sql-coach"].as_str(), disk["tidy-tests"].as_str()), ("2.0.0", "1.0.0", "1.0.0"));
    assert_eq!(w.run(&["map-maker"]).out, "map-maker did not change\n");
    let wrong = w.run(&["map-makr"]);
    assert_eq!((wrong.code, wrong.err.as_str()), (Some(2), "No skill is called map-makr. Did you mean skills-update map-maker?\n"));
}

#[test]
fn one_right_name_and_one_wrong() {
    let w = World::one_of_each();
    let said = w.run(&["sql-coach", "typo"]);
    assert!(said.code == Some(2) && said.err.contains("No skill is called typo"), "{}{}", said.out, said.err);
    assert!(said.out.contains("sql-coach") && said.out.contains("1.0.0 → 2.0.0"), "{}", said.out);
    let said = w.run(&["map-maker", "typo", "--json"]);
    assert_eq!((said.names("updated"), &said.json()["unknown"]), (vec!["map-maker".to_string()], &json!(["typo"])), "{}", said.out);
}

/// A skill can have the name of a command.
#[test]
fn after_two_dashes_everything_is_a_name() {
    let w = World::with(&[("gemini", "last"), ("gemini", "show")], "1.0.0", "2.0.0");
    assert_eq!(w.run(&["--json", "--", "last"]).names("updated"), ["last"]);
    assert_eq!(w.run(&["show", "--json", "--", "last"]).json()[0]["name"], "last");
    assert_eq!(w.run(&["last", "--", "show"]).code, Some(2));
    assert_eq!(w.disk()["show"], "1.0.0");
}

/// Before the first run nothing is known by name. When a tool cannot say what it has, that is the news.
#[test]
fn a_name_that_could_be_on_a_list_nobody_can_read() {
    let w = World::one_of_each();
    w.rule("claude plugin list => fail not now");
    let said = w.run(&["sql-coach", "--json"]);
    assert_eq!((said.code, said.names("failed")), (Some(1), vec!["Claude Code plugins".to_string()]), "{}", said.out);
}

/// What the daily run updated is news until a person has seen it.
#[test]
fn the_daily_run_is_not_forgotten() {
    let w = World::one_of_each();
    assert_eq!(w.run(&["--daily"]).out, "");
    let by_hand = w.run(&[]);
    assert!(by_hand.out.starts_with("6 updated today at "), "{}", by_hand.out);
    assert!(w.run(&[]).out.starts_with("Nothing new\n6 unchanged."));
}

/// Looking at the last answer in a terminal is seeing it. In a pipe nobody may have looked.
#[test]
fn news_is_old_once_it_was_seen() {
    let w = World::one_of_each();
    w.run(&["--daily"]);
    for screen in [None, Some(80)] {
        w.0.screen(screen);
        assert!(w.run(&["last"]).out.contains("6 updated"), "{screen:?}");
    }
    w.0.screen(None);
    assert!(w.run(&[]).out.starts_with("Nothing new\n"));
}

#[test]
fn a_new_terminal_is_quiet_unless_something_needs_you() {
    let w = World::with(&[COACH, HANDBOOK], "1.0.0", "2.0.0");
    assert_eq!(w.run(&["nudge"]).out, "");
    for (why, nudge) in [(AWAY, ""), (PASSWORD, "team-handbook could not be updated. skills-update last\n")] {
        w.calm();
        w.unreachable("team", why);
        w.run(&["--daily"]);
        assert_eq!(w.run(&["nudge"]).out, nudge, "{why}");
    }
    w.calm();
    w.run(&["--daily"]);
    assert_eq!(w.run(&["nudge"]).out, "");
}

#[test]
fn three_bad_days_in_a_row_need_you() {
    let w = World::with(&[MAPS], "1.0.0", "2.0.0");
    w.unreachable("map-maker", AWAY);
    for _ in 0..2 {
        w.run(&["--daily"]);
        w.run(&["--daily"]);
        assert_eq!(w.run(&["nudge"]).out, "");
        w.0.wait_days(1);
    }
    w.run(&["--daily"]);
    assert_eq!(w.run(&["nudge"]).out, "map-maker could not be updated. skills-update last\n");
    assert!(w.run(&["last"]).out.contains("It has failed 3 days in a row."));
}

#[test]
fn a_daily_run_that_stopped_is_said() {
    let w = World::with(&[COACH], "1.0.0", "1.0.0");
    w.run(&["--daily"]);
    assert_eq!(w.run(&["daily", "9:30"]).code, Some(0));
    w.0.wait_days(5);
    assert_eq!(w.run(&["nudge"]).out, "Your skills have not updated for 5 days. skills-update last\n");
    let last = w.run(&["last"]).out;
    let start = "The daily run stopped 5 days ago\n  It is switched on, but did not run to its end. skills-update daily 09:30\n";
    assert!(last.starts_with(start), "{last}");
    w.drop("program");
    assert!(w.run(&["last"]).out.contains("The program it starts was moved."));
}

#[test]
fn the_daily_run_is_switched_on_and_off() {
    let w = World::new("empty");
    let on = w.run(&["daily"]);
    assert!(on.code == Some(0) && on.out.starts_with("Runs every day at 10:00\n"), "{}{}", on.out, on.err);
    let text = w.text(PLIST);
    assert!(text.contains("<string>/w/program</string><string>--daily</string>") && text.contains("<integer>10</integer>"), "{text}");
    assert!(!text.contains("node"), "{text}");
    assert_eq!(w.run(&["daily", "8:30", "--json"]).json()["at"], "08:30");
    assert_eq!(w.run(&["daily", "--json"]).json()["on"], true);
    for wrong in ["25:00", "+8:+5", "8:5", "8", "8:60"] {
        assert_eq!(w.run(&["daily", wrong]).code, Some(2), "{wrong}");
    }
    assert_eq!(w.run(&["daily", "off"]).out, "Off. It runs only when you ask.\n");
    assert!(!w.there(PLIST) && !w.there("world/scheduled"));
    assert_eq!(w.run(&["daily", "--json"]).json()["on"], false);
}

/// The job of the program before this one would update the same skills.
#[test]
fn the_older_daily_job_goes_first() {
    let w = World::new("empty");
    w.put("home/Library/LaunchAgents/local.skills-update.plist", "");
    w.put("world/scheduled", "");
    let said = w.run(&["daily", "10:00"]);
    assert_eq!(said.code, Some(1));
    assert!(said.err.contains("launchctl bootout gui/501/local.skills-update && rm "), "{}", said.err);
    assert!(!w.there(PLIST));
}

#[test]
fn a_daily_run_that_cannot_be_switched_on_keeps_the_one_before() {
    let w = World::new("empty");
    w.run(&["daily", "9:00"]);
    w.rule("launchctl bootstrap => exit 5");
    assert_eq!(w.run(&["daily", "11:00"]).code, Some(1));
    assert_eq!(w.run(&["daily", "--json"]).json()["at"], "09:00");
}

#[test]
fn without_launchd_there_is_a_line_for_cron() {
    let w = World::new("empty");
    w.drop("bin/launchctl");
    let said = w.run(&["daily", "7:05"]);
    assert_eq!(said.code, Some(1));
    assert!(said.err.contains("5 7 * * * '/w/program' --daily"), "{}", said.err);
}

/// launchd gives the daily run none of the settings of a terminal, so it uses the ones of the last run in one.
#[test]
fn the_daily_run_finds_what_a_terminal_finds() {
    let w = World::with(&[HINTS], "1.0.0", "1.0.0");
    w.rename("home/.agents/.skill-lock.json", "home/own/skills/.skill-lock.json");
    let set = ("XDG_STATE_HOME", "/w/home/own");
    assert_eq!(w.run_with(&["--json"], set.0, set.1).json()["unchanged"], 1);
    w.newer("skills/type-hints");
    w.run(&["--daily"]);
    assert_eq!(w.run_with(&["last", "--json"], set.0, set.1).names("updated"), ["type-hints"]);
}

/// The daily run starts with almost no folders to look for tools in.
#[test]
fn the_daily_run_finds_the_tools_of_a_terminal() {
    let w = World::one_of_each();
    w.0.set("SKILLS_UPDATE_PATH", None);
    assert_eq!(w.run_with(&["last", "--json"], "PATH", "/w/bin").code, Some(0));
    assert_eq!(w.run_with(&["--json"], "PATH", "/w/bin").names("updated").len(), 6);
    w.0.forget_calls();
    w.run(&["--daily"]);
    assert_eq!(w.run(&["last", "--json"]).counts().1, [0, 6, 0, 0]);
    assert!(w.0.calls().iter().any(|c| c.starts_with("gemini ")), "{:?}", w.0.calls());
}

#[test]
fn one_skill_in_full() {
    let w = World::one_of_each();
    w.rule(&format!("gemini => fail {AWAY}"));
    w.run(&["--json"]);
    let good = w.run(&["show", "sql-coach"]).out;
    for part in ["sql-coach  Claude Code", "1.0.0 → 2.0.0", "-Version 1.0.0", "+Version 2.0.0"] {
        assert!(good.contains(part), "{part}: {good}");
    }
    let bad = w.run(&["show", "map-maker"]).out;
    for part in ["Failed Its server did not answer.", "ETIMEDOUT", "gemini extensions update map-maker"] {
        assert!(bad.contains(part), "{part}: {bad}");
    }
    assert_eq!(w.run(&["show", "map-maker", "--json"]).json()[0]["state"], "failed");
    assert_eq!(w.run(&["show"]).code, Some(2));
    assert!(w.run(&["all"]).out.contains("Gemini CLI\n  map-maker"));
    assert_eq!(w.run(&["all", "--json"]).json().as_array().unwrap().len(), 6);
}

/// A file or another program gets no colors and no cut names.
#[test]
fn a_pipe_gets_plain_text() {
    let long = "a-skill-with-a-name-that-somebody-made-much-longer-than-any-screen-is-wide-so-it-is-cut";
    let w = World::with(&[("claude", &format!("data/{long}"))], "1.0.0", "2.0.0");
    let said = w.run(&[]);
    assert!(said.out.contains(long) && !said.out.contains('\u{1b}') && !said.err.contains('\u{1b}'), "{}", said.out);
}

/// Nothing is wider than the terminal, and color is never needed to read it.
#[test]
fn an_answer_fits_the_terminal() {
    let wide = |line: &str| crate::ask::plain(line).chars().count();
    for width in [40, 60, 80, 132] {
        let w = World::new("usual");
        w.0.screen(Some(width));
        for args in [&[][..], &["last"], &["all"], &["show", "sql-coach"], &["daily"], &["help"]] {
            let said = w.run(args);
            assert!(said.out.contains('\u{1b}'), "{args:?} has no color");
            let too_wide: Vec<&str> = said.out.lines().filter(|l| wide(l) > width).collect();
            assert!(too_wide.is_empty(), "{args:?} at {width}: {too_wide:#?}");
            w.0.set("NO_COLOR", Some("1"));
            let plain = w.run(args);
            w.0.set("NO_COLOR", None);
            assert!(!plain.out.contains('\u{1b}'), "{args:?} has color");
        }
    }
}

/// Chinese and Japanese letters are two columns wide.
#[test]
fn wide_letters_fit_the_terminal() {
    let w = World::new("empty");
    w.add("clone", &format!(".codex/skills/{}", "表の書き方".repeat(8)), "one", "one");
    w.run(&["--json"]);
    w.0.screen(Some(80));
    let said = crate::ask::plain(&w.run(&["all"]).out);
    let wide = |line: &str| line.chars().map(|c| if ('\u{3000}'..='\u{9fff}').contains(&c) { 2 } else { 1 }).sum::<usize>();
    assert!(said.contains("表の書き方") && said.lines().all(|l| wide(l) <= 80), "{said}");
}

#[test]
fn the_list_of_all_skills_names_those_that_failed() {
    let w = World::new("usual");
    w.run(&[]);
    for width in [None, Some(100)] {
        w.0.screen(width);
        let said = w.run(&["all"]).out;
        let line = said.lines().find(|l| l.contains("team-handbook")).unwrap();
        assert!(line.contains("failed"), "{said}");
    }
}

#[test]
fn mistakes_say_what_to_do() {
    let w = World::new("empty");
    let help = w.run(&["help"]).out;
    for what in ["update everything", "update one", " last ", " show NAME", " all ", " daily 10:00", " daily off", " nudge ", "--json"] {
        assert!(help.contains(what), "{what} is missing: {help}");
    }
    assert!(w.run(&["help", "--json"]).json().as_array().unwrap().len() > 5);
    assert_eq!(w.run(&["--version"]).out, concat!("skills-update ", env!("CARGO_PKG_VERSION"), "\n"));
    let wrong = w.run(&["--nonsense", "--json"]);
    assert!(wrong.code == Some(2) && wrong.json()["error"].is_string(), "{}", wrong.out);
    assert!(w.run(&["lst"]).err.contains("Did you mean skills-update last?"));
    assert!(w.run(&["rel"]).err.contains("skills-update all lists them."), "too far from anything");
    assert_eq!(w.run(&["last", "now"]).code, Some(2));
    w.0.set("HOME", None);
    assert_eq!(w.run(&[]).code, Some(2));
}

/// Notes that cannot be read are as good as none. Nothing is lost with them.
#[test]
fn broken_notes_do_not_stop_a_run() {
    let w = World::one_of_each();
    w.put(STATE, "{\"skills\": [{");
    assert_eq!(w.run(&["--json"]).counts(), (Some(0), [6, 0, 0, 0]));
}

/// Where nothing can be noted nothing is updated, because a kill could not be put right.
#[test]
fn without_notes_nothing_is_touched() {
    for dir in ["home/.local", "home/.local/state/skills-update"] {
        let w = World::one_of_each();
        w.run(&["help"]);
        w.0.hand().make_dirs(&w.at("home/.local/state/skills-update/open"));
        w.mode(dir, 0o555);
        if dir.ends_with("local") {
            w.drop_closed("home/.local/state");
        }
        let said = w.run(&["--json"]);
        assert!(said.code == Some(1) && said.err.contains("Nothing was updated."), "{dir}: {}{}", said.out, said.err);
        w.all_are("1.0.0", dir);
        assert!(w.0.calls().is_empty(), "{dir}: {:?}", w.0.calls());
    }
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

/// A list that is there and cannot be read hides skills. That is a failure, not "nothing new".
#[test]
fn a_damaged_list_is_a_failure() {
    for (file, name) in [
        ("home/.agents/.skill-lock.json", "type-hints"),
        ("home/.gemini/extensions/map-maker/gemini-extension.json", "map-maker"),
        ("home/.claude/plugins/installed_plugins.json", "sql-coach"),
    ] {
        let w = World::one_of_each();
        w.run(&["--json"]);
        let whole = w.text(file);
        for half in 0..whole.trim_end().len() {
            // Every length for the short ones, and some of the long ones.
            if half % (whole.len() / 40 + 1) != 0 {
                continue;
            }
            let w = super::World(w.0.again());
            w.put(file, &whole[..half]);
            for said in [w.run(&["--json"]), w.run(&[name, "--json"])] {
                assert!(said.code == Some(1) && !said.names("failed").is_empty(), "{half} letters of {file}: {}", said.out);
            }
            w.put(file, &whole);
            assert_eq!(w.run(&["--json"]).code, Some(0), "{file}");
        }
    }
}

/// gh said how many updates there are and then broke off.
#[test]
fn a_plan_is_not_a_result() {
    let w = World::with(&[COLOUR, PAGE], "one", "two");
    w.rule(&format!("gh => plan-then {AWAY}"));
    assert_eq!(w.run(&["--json"]).counts().1, [0, 0, 0, 2]);
}

/// One skill gh cannot use is the problem of that skill only, and the reason given is its own.
#[test]
fn a_skill_gh_does_not_understand_fails_alone() {
    let w = World::with(&[COLOUR, PAGE], "one", "two");
    let file = "home/.claude/skills/page-speed/SKILL.md";
    w.put(file, &w.text(file).replace("https://github.com/made-up/skills", "nowhere"));
    let said = w.run(&["--json"]);
    assert_eq!((said.names("updated"), said.names("failed")), (vec!["colour-check".to_string()], vec!["page-speed".to_string()]));
    assert!(said.json()["failed"][0]["why"].as_str().unwrap().contains("nvalid repository"), "{}", said.out);
}

#[test]
fn a_skill_that_was_pinned_stays() {
    let w = World::with(&[COLOUR], "one", "two");
    let file = "home/.claude/skills/colour-check/SKILL.md";
    w.put(file, &w.text(file).replacen("  github-path", "  github-pinned: v1\n  github-path", 1));
    let said = w.run(&["--json"]);
    assert_eq!(said.json()["skipped"][0]["why"], "It is pinned to v1.", "{}", said.out);
    w.all_are("one", "pinned");
}

#[test]
fn a_name_that_sounds_like_an_error_is_only_a_name() {
    let w = World::with(&[("gemini", "error-finder")], "1.0.0", "2.0.0");
    assert_eq!(w.run(&["--json"]).names("updated"), ["error-finder"]);
    assert_eq!(w.run(&["--json"]).counts(), (Some(0), [0, 1, 0, 0]));
}

#[test]
fn an_error_in_what_codex_answers_is_a_failure() {
    let w = World::with(&[SHELL], "1.0.0", "2.0.0");
    w.rule("codex plugin marketplace upgrade => errors git fetch failed: could not resolve host: example.test");
    let said = w.run(&["--json"]);
    assert_eq!(said.names("failed"), ["shell-safety"]);
    assert_eq!(said.json()["failed"][0]["why"], "Its server could not be found.");
}

/// The Finder leaves a file in every folder it shows.
#[test]
fn a_note_of_the_finder_is_not_a_cut_off_run() {
    let w = World::one_of_each();
    w.run(&["--json"]);
    w.put("home/.local/state/skills-update/open/.DS_Store", "x");
    assert_eq!(w.run(&["--json"]).code, Some(0));
    assert!(w.run(&["last"]).out.starts_with("Nothing new"));
}

#[test]
fn names_that_are_nearly_the_same() {
    let long = format!(".codex/skills/{}", "a".repeat(248));
    let w = World::with(&[("skills", "next.js"), ("skills", "next_js"), ("clone", &long)], "one", "two");
    assert_eq!(w.run(&["--json"]).counts(), (Some(0), [3, 0, 0, 0]));
}

/// What is in a skill comes from strangers, so it must not be able to steer the terminal.
#[test]
fn nothing_in_a_skill_can_steer_the_terminal() {
    let w = World::with(&[MAPS], "1.0.0", "2.0.0");
    let bad = "\u{1b}]0;owned\u{7}\u{1b}[2J";
    w.put("world/newest/gemini/map-maker/guide/a.md", &format!("Version 2.0.0\n{bad}hello\n"));
    let about = "home/.gemini/extensions/map-maker/gemini-extension.json";
    w.put(about, &json!({"name": format!("map-{bad}maker"), "version": format!("1{bad}")}).to_string());
    for args in [&["--json"][..], &["last"], &["show", "map-maker"], &["all"]] {
        let said = w.run(args);
        assert!(!said.out.contains('\u{1b}') && !said.out.contains('\u{7}'), "{args:?}: {:?}", said.out);
    }
}

/// Two runs, whatever each terminal has set: the second waits, and then shows what the first did.
#[test]
fn two_runs_take_turns_and_the_second_shows_the_first() {
    let w = World::one_of_each();
    let (first, film) = w.film(&["--daily"]);
    assert_eq!(first.code, Some(0));
    let (last, mut waited) = (film.steps.len(), 0);
    for n in film.locked..last {
        let two = World(film.going_on_at(n, last, n as u64));
        let said = two.run_with(&["--json"], "XDG_STATE_HOME", "/w/home/own");
        assert_eq!(said.code, Some(0), "{}: {}", film.about(n), said.out);
        // When the first one had written its answer before the second came, the second looks for itself.
        if said.err.contains("Another update is running") && two.0.calls().is_empty() {
            waited += 1;
            assert_eq!(said.names("updated").len(), 6, "{}: {}", film.about(n), said.out);
        }
        two.all_are("2.0.0", "two runs");
        two.nothing_left("two runs");
    }
    assert!(waited * 10 > (last - film.locked) * 9, "only {waited} of {last} waited");
}

/// A run that only wants some skills has to do them itself, whatever the run before it did.
#[test]
fn a_named_run_after_another_does_its_own_work() {
    let w = World::one_of_each();
    let (_, film) = w.film(&["map-maker"]);
    let two = World(film.going_on_at(film.locked, film.steps.len(), 3));
    assert_eq!(two.run(&["sql-coach", "--json"]).names("updated"), ["sql-coach"]);
    assert_eq!((two.disk()["map-maker"].as_str(), two.disk()["type-hints"].as_str()), ("2.0.0", "1.0.0"));
}
