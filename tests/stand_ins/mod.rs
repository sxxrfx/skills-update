//! Plays claude, codex, gemini, gh, pnpm, npx and launchctl, on a real disk or on one made of plain data.
//!
//! Each one writes to the disk in the same order as the real tool, so stopping it halfway leaves what the real one
//! would leave. The folder `world` has `newest` (what the servers have), `rules` (what goes wrong), `calls` (what was
//! asked) and `unreachable`, where a line `NAME TEXT` makes one source fail. Nothing here shares code with the program.
//!
//! A rule is `WORDS => ACTION; ACTION`, where WORDS is part of the command line. The actions are `slow MS`, `hang`,
//! `hang-at N`, `die-at N`, `both-at N`, `parent-at N`, `fail TEXT`, `exit N`, `lie`, `stubborn`, `child`, `each MS`,
//! which makes every step slow, and `plan-then TEXT` and `errors TEXT`, which are what gh and codex say when they end
//! too early.
use serde_json::{Value, json};
use std::cell::Cell;
use std::path::{Path, PathBuf};

mod homes;
pub mod real;
pub use homes::{add, check, make};

pub const TOOLS: [&str; 8] = ["claude", "codex", "gemini", "gh", "pnpm", "npx", "git", "launchctl"];

/// The disk a stand-in works on, and what else it needs from the computer.
pub trait Host {
    fn read(&self, file: &Path) -> Option<String>;
    /// The names in a folder, sorted.
    fn list(&self, dir: &Path) -> Vec<String>;
    /// Whether it is there, also as a link that leads nowhere.
    fn there(&self, place: &Path) -> bool;
    fn is_dir(&self, place: &Path) -> bool;
    fn is_link(&self, place: &Path) -> bool;
    fn real(&self, place: &Path) -> Option<PathBuf>;
    fn make_dirs(&self, dir: &Path);
    fn write(&self, file: &Path, text: &str);
    fn remove(&self, place: &Path);
    fn rename(&self, from: &Path, to: &Path) -> Result<(), String>;
    fn link(&self, to: &Path, at: &Path) -> Result<(), String>;
    fn out(&self, line: &str);
    fn err(&self, line: &str);
    fn var(&self, key: &str) -> Option<String>;
    /// Called before every change to the disk, with its number, so that a rule can stop the tool there.
    fn step(&self, rules: &Rules, n: u32);
    /// A second process that keeps writing into the folder, as a tool's own helper might.
    fn helper(&self, dir: &Path);
    fn git(&self, dir: &Path, args: &[&str]) -> (bool, String);
    /// Ends the tool, because the disk said no to something it needs.
    fn give_up(&self, why: &str) -> !;
}

/// What goes wrong in one call.
#[derive(Default, Clone)]
pub struct Rules(Vec<(String, String)>);

impl Rules {
    pub fn of(host: &dyn Host, world: &Path, line: &str) -> Rules {
        let all = host.read(&world.join("rules")).unwrap_or_default();
        let found = all.lines().filter_map(|l| l.split_once(" => ")).find(|(words, _)| line.contains(words));
        let split = found.map(|(_, actions)| actions.split(';').map(str::trim).map(|a| a.split_once(' ').unwrap_or((a, ""))));
        Rules(split.into_iter().flatten().map(|(a, b)| (a.into(), b.into())).collect())
    }
    pub fn get(&self, action: &str) -> Option<&str> {
        self.0.iter().find(|(a, _)| a == action).map(|(_, b)| b.as_str())
    }
    pub fn has(&self, action: &str) -> bool {
        self.get(action).is_some()
    }
    pub fn number(&self, action: &str) -> Option<u64> {
        self.get(action)?.parse().ok()
    }
}

/// One call of a stand-in.
pub struct Play<'a> {
    pub host: &'a dyn Host,
    pub world: &'a Path,
    pub home: &'a Path,
    pub rules: &'a Rules,
    steps: Cell<u32>,
}

fn json_of(text: Option<String>) -> Value {
    text.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null)
}

fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap()
}

pub fn hash(text: &str) -> String {
    let h = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    format!("{h:016x}{h:016x}{h:016x}")[..40].to_string()
}

/// Every file below a folder except those of git, by its short name.
pub fn files(host: &dyn Host, dir: &Path) -> Vec<PathBuf> {
    fn into(host: &dyn Host, dir: &Path, short: &Path, all: &mut Vec<PathBuf>) {
        for name in host.list(dir).into_iter().filter(|n| n != ".git") {
            let (place, short) = (dir.join(&name), short.join(&name));
            if host.is_dir(&place) && !host.is_link(&place) { into(host, &place, &short, all) } else { all.push(short) }
        }
    }
    let mut all = Vec::new();
    into(host, dir, Path::new(""), &mut all);
    all
}

pub fn field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().find_map(|l| l.trim().strip_prefix(key)?.strip_prefix(':')).map(str::trim)
}

fn with_marks(text: &str, repo: &str, path: &str) -> String {
    let marks = format!(
        "metadata:\n  github-repo: https://github.com/{repo}\n  github-path: {path}\n  github-ref: refs/heads/main\n  github-tree-sha: {}\n---\n",
        hash(text)
    );
    let (head, body) = text[4..].split_once("---\n").unwrap();
    format!("---\n{head}{marks}{body}")
}

/// Plays the tool called `name`, and gives the number it ends with.
pub fn play(host: &dyn Host, world: &Path, home: &Path, rules: &Rules, name: &str, args: &[&str]) -> i32 {
    let p = Play { host, world, home, rules, steps: Cell::new(0) };
    let code = match name {
        "claude" => p.claude(args),
        "codex" => p.codex(args),
        "gemini" => p.gemini(args),
        "gh" => p.gh(args),
        "pnpm" | "npx" => p.skills(args),
        "launchctl" => p.launchctl(args),
        other => panic!("nobody plays {other}"),
    };
    rules.number("exit").map_or(code, |n| i32::try_from(n).unwrap())
}

impl Play<'_> {
    fn step(&self) {
        self.steps.set(self.steps.get() + 1);
        self.host.step(self.rules, self.steps.get());
    }

    fn rename(&self, from: &Path, to: &Path) {
        self.host.rename(from, to).unwrap_or_else(|why| self.host.give_up(&why));
    }

    fn put(&self, file: &Path, text: &str) {
        self.host.make_dirs(file.parent().unwrap());
        self.host.write(file, text);
    }

    /// Copies file by file, each of them a step.
    fn copy_slowly(&self, from: &Path, to: &Path) {
        for f in files(self.host, from) {
            self.step();
            self.put(&to.join(&f), &self.host.read(&from.join(&f)).unwrap());
        }
    }

    fn json(&self, file: &Path) -> Value {
        json_of(self.host.read(file))
    }

    /// Why this source cannot be reached, if it cannot.
    fn unreachable(&self, name: &str) -> Option<String> {
        let all = self.host.read(&self.world.join("unreachable")).unwrap_or_default();
        all.lines().filter_map(|l| l.split_once(' ')).find(|(n, _)| *n == name).map(|(_, why)| why.to_string())
    }

    fn helper(&self, dir: &Path) {
        if self.rules.has("child") {
            self.host.helper(dir);
        }
    }

    fn claude(&self, args: &[&str]) -> i32 {
        let h = self.host;
        let plugins = self.home.join(".claude/plugins");
        let (record, markets) = (plugins.join("installed_plugins.json"), plugins.join("marketplaces"));
        let failed = |command: &str, text: &str| {
            h.out(&json!({"command": command, "outcome": "failed", "message": text, "failureCode": "error_unknown"}).to_string());
            h.err(&format!("✘ Failed: {text}"));
            1
        };
        match args {
            ["plugin", "list", "--json"] => {
                if let Some(text) = self.rules.get("fail") {
                    h.err(&format!("✘ {text}"));
                    return 1;
                }
                let mut list = vec![json!({"id": "part-of-claude@builtin", "version": "unknown", "scope": "user"})];
                for (id, entries) in self.json(&record)["plugins"].as_object().into_iter().flatten() {
                    for e in entries.as_array().unwrap() {
                        let mut e = e.clone();
                        e["id"] = json!(id);
                        list.push(e);
                    }
                }
                h.err("a warning that has nothing to do with the list");
                h.out(&pretty(&json!(list)));
                0
            }
            ["plugin", "marketplace", "update", rest @ ..] => {
                let all: Vec<String> = rest.first().map_or_else(|| h.list(&markets), |name| vec![name.to_string()]);
                let mut good = 0;
                for name in &all {
                    if let Some(text) = self.rules.get("fail").map(str::to_string).or_else(|| self.unreachable(name)) {
                        if rest.is_empty() {
                            continue;
                        }
                        return failed("marketplace-update", &format!("Failed to refresh marketplace '{name}': {text}"));
                    }
                    good += 1;
                    if self.rules.has("lie") {
                        continue;
                    }
                    let clone = markets.join(format!("{name}..~abcdef"));
                    self.copy_slowly(&self.world.join("newest/claude").join(name), &clone);
                    self.step();
                    h.remove(&markets.join(name));
                    self.step();
                    self.rename(&clone, &markets.join(name));
                }
                if rest.contains(&"--json") {
                    h.out(&json!({"command": "marketplace-update", "outcome": "ok", "marketplace": all[0]}).to_string());
                } else {
                    h.out("Updating marketplaces...");
                    if good < all.len() {
                        h.out(&format!("✘ Updated {good} marketplaces, but not all"));
                        return 1;
                    }
                    h.out(&format!("✔ Successfully updated {good} marketplaces"));
                }
                0
            }
            ["plugin", "update", id, ..] => {
                if let Some(text) = self.rules.get("fail") {
                    return failed("update", text);
                }
                let (name, market) = id.split_once('@').unwrap();
                let mut all = self.json(&record);
                let source = markets.join(market).join("plugins").join(name);
                let newest = self.json(&source.join(".claude-plugin/plugin.json"));
                let Some(newest) = newest["version"].as_str() else {
                    return failed("update", &format!("Plugin \"{name}\" not found"));
                };
                let old = all["plugins"][*id][0]["version"].as_str().unwrap().to_string();
                let done = |outcome: &str| {
                    h.out(
                        &json!({"command": "update", "outcome": "ok", "plugin": id, "message": "…", "updateOutcome": outcome, "oldVersion": old, "newVersion": newest})
                            .to_string(),
                    );
                    0
                };
                if old == newest {
                    return done("up_to_date");
                }
                if self.rules.has("lie") {
                    return done("updated");
                }
                let folder = plugins.join("cache").join(market).join(name).join(newest);
                // The real one takes a folder that is already there as it is, even when half of it is missing.
                if !h.there(&folder) {
                    self.copy_slowly(&source, &folder);
                }
                self.helper(&folder);
                let Some(sha) = h.read(&markets.join(market).join(".gcs-sha")) else {
                    return failed("update", &format!("Marketplace '{market}' is gone"));
                };
                let row = &mut all["plugins"][*id][0];
                row["version"] = json!(newest);
                row["gitCommitSha"] = json!(sha);
                row["installPath"] = json!(folder);
                self.step();
                self.put(&record.with_extension("tmp"), &pretty(&all));
                self.step();
                self.rename(&record.with_extension("tmp"), &record);
                h.err("a warning that has nothing to do with the result");
                done("updated")
            }
            _ => 2,
        }
    }

    fn codex(&self, args: &[&str]) -> i32 {
        let h = self.host;
        let markets = self.home.join(".codex/.tmp/marketplaces");
        let names: Vec<String> = h.list(&markets).into_iter().filter(|n| !n.starts_with('.')).collect();
        match args {
            ["plugin", "marketplace", "list", "--json"] => {
                if let Some(text) = self.rules.get("fail") {
                    h.err(&format!("Error: {text}"));
                    return 1;
                }
                let row = |n: &String| json!({"name": n, "root": markets.join(n), "marketplaceSource": {"sourceType": "git", "source": "https://example.test/x.git"}});
                h.out(&json!({"marketplaces": names.iter().map(row).collect::<Vec<_>>()}).to_string());
                0
            }
            ["plugin", "marketplace", "upgrade", rest @ ..] => {
                let wanted: Vec<&String> = names.iter().filter(|n| rest.first().is_none_or(|r| r.starts_with('-') || r == n)).collect();
                if let Some(text) = self.rules.get("fail") {
                    h.err(&format!("Failed to upgrade marketplace `{}`: {text}\nError: 1 upgrade failure(s) occurred.", wanted[0]));
                    return 1;
                }
                if let Some(text) = self.rules.get("errors") {
                    let errors = json!([{"marketplaceName": wanted[0], "message": text}]);
                    h.out(&json!({"selectedMarketplaces": wanted, "upgradedRoots": [], "errors": errors}).to_string());
                    return 0;
                }
                for name in &wanted {
                    let (staging, to) = (markets.join(".staging"), markets.join(name));
                    h.remove(&staging);
                    self.copy_slowly(&self.world.join("newest/codex").join(name), &staging.join("new"));
                    self.step();
                    self.rename(&to, &staging.join("old"));
                    self.step();
                    self.rename(&staging.join("new"), &to);
                    self.step();
                    h.remove(&staging);
                }
                if rest.contains(&"--json") {
                    h.out(&json!({"selectedMarketplaces": wanted, "upgradedRoots": [], "errors": []}).to_string());
                } else {
                    h.out(if wanted.is_empty() { "No configured Git marketplaces to upgrade." } else { "Upgraded." });
                }
                0
            }
            _ => 2,
        }
    }

    /// Clears the old folder before it writes the new one, and signs one file that lists every extension.
    fn gemini(&self, args: &[&str]) -> i32 {
        let h = self.host;
        let (dir, store) = (self.home.join(".gemini/extensions"), self.home.join(".gemini/extension_integrity.json"));
        let ["extensions", "update", which] = args else { return 2 };
        for name in if *which == "--all" { h.list(&dir) } else { vec![which.to_string()] } {
            let (from, to) = (self.world.join("newest/gemini").join(&name), dir.join(&name));
            let version = |d: &Path| self.json(&d.join("gemini-extension.json"))["version"].as_str().unwrap_or("?").to_string();
            if let Some(text) = self.rules.get("fail").map(str::to_string).or_else(|| self.unreachable(&name)) {
                // The real one says so and still ends as if all went well.
                h.err(&format!("Failed to check for updates for extension \"{name}\": {text}"));
                h.out(&format!("Extension \"{name}\" is already up to date."));
                continue;
            }
            let (old, new) = (version(&to), version(&from));
            if old == new {
                h.out(&format!("Extension \"{name}\" is already up to date."));
                continue;
            }
            self.step();
            h.remove(&to);
            self.copy_slowly(&from, &to);
            self.helper(&to);
            let mut all = self.json(&store);
            all["store"][&name] = json!(hash(&new));
            all["signature"] = json!(hash(&all["store"].to_string()));
            self.step();
            self.put(&store, "");
            self.step();
            self.put(&store, &all.to_string());
            h.out(&format!("Extension \"{name}\" successfully updated: {old} → {new}."));
        }
        0
    }

    fn gh(&self, args: &[&str]) -> i32 {
        let h = self.host;
        let ["skill", "update", "--all", rest @ ..] = args else { return 2 };
        if let Some(text) = self.rules.get("fail") {
            h.err(text);
            return 1;
        }
        let roots: Vec<PathBuf> = match rest {
            ["--dir", dir] => vec![PathBuf::from(dir)],
            _ => [".agents/skills", ".claude/skills", ".codex/skills", ".cursor/skills"].map(|d| self.home.join(d)).into(),
        };
        let (mut code, mut said, mut news) = (0, false, Vec::new());
        let below = |d: &Path| h.list(d).into_iter().map(|n| d.join(n)).filter(|p| h.is_dir(p) && !h.is_link(p)).collect::<Vec<_>>();
        // It finds NAME/SKILL.md and one folder deeper, and names the deeper ones ABOVE/NAME.
        let mut found = Vec::new();
        for root in &roots {
            for dir in below(root) {
                let deeper = if h.there(&dir.join("SKILL.md")) { vec![dir] } else { below(&dir) };
                found.extend(deeper.into_iter().map(|d| (d.strip_prefix(root).unwrap().display().to_string(), d)));
            }
        }
        for (name, dir) in found {
            let Some(text) = h.read(&dir.join("SKILL.md")) else { continue };
            let Some(repo) = field(&text, "github-repo") else {
                h.err(&format!(
                    "! {name} has no GitHub metadata. Run `gh skill update {name}` interactively to add metadata, or reinstall to enable updates"
                ));
                continue;
            };
            let repo = repo.trim_start_matches("https://github.com/").to_string();
            if !repo.contains('/') {
                h.err(&format!("! Skipping {name}: invalid repository metadata: {repo}"));
                continue;
            }
            if let Some(text) = self.unreachable(&repo) {
                // The real one names one skill of a repository it cannot reach, and stays silent about the others.
                if !std::mem::replace(&mut said, true) {
                    h.err(&format!("! Skipping {name}: could not resolve {repo}: {text}"));
                }
                continue;
            }
            let from = self.world.join("newest/gh").join(&repo).join(field(&text, "github-path").unwrap());
            let (newest, old) = (h.read(&from.join("SKILL.md")).unwrap(), field(&text, "github-tree-sha").unwrap().to_string());
            if hash(&newest) != old {
                news.push((name, repo, from, dir, newest, old));
            }
        }
        if news.is_empty() {
            h.err("All skills are up to date.");
            return code;
        }
        h.err(&format!("\n{} update(s) available:", news.len()));
        if let Some(text) = self.rules.get("plan-then") {
            h.err(text);
            return 1;
        }
        for (name, repo, _, _, newest, old) in &news {
            h.out(&format!("  • {name} ({repo}) {} > {} [main]", &old[..7], &hash(newest)[..7]));
        }
        h.err("");
        for (name, repo, from, dir, newest, _) in news {
            if let Err(why) = self.gh_one(&name, &repo, &from, &dir, &newest) {
                h.err(&format!("X Failed to update {name}: {why}"));
                code = 1;
            } else {
                h.out(&format!("Updated {name}"));
            }
        }
        code
    }

    fn gh_one(&self, name: &str, repo: &str, from: &Path, dir: &Path, newest: &str) -> Result<(), String> {
        let h = self.host;
        let short = name.rsplit('/').next().unwrap();
        if h.there(&self.world.join("breaks").join(short)) {
            return Err("could not write".into());
        }
        let staged = dir.with_file_name(format!(".{short}.gh-skill-update-1"));
        self.copy_slowly(from, &staged);
        self.step();
        self.put(&staged.join("SKILL.md"), &with_marks(newest, repo, from.file_name().unwrap().to_str().unwrap()));
        // It writes its list of skills in place: emptied first, then filled.
        let list = self.home.join(".agents/.skill-lock.json");
        let mut all = self.json(&list);
        if all.is_null() {
            all = json!({"version": 3, "skills": {}});
        }
        all["skills"][short] = json!({"source": repo, "skillFolderHash": hash(newest)});
        self.step();
        self.put(&list, "");
        self.step();
        self.put(&list, &pretty(&all));
        // The folder stays, and what is in it moves out and in one by one.
        let old = dir.with_file_name(format!(".{short}.gh-skill-backup-1"));
        h.make_dirs(&old);
        let mut moved = Vec::new();
        for f in h.list(dir) {
            self.step();
            let aside = h.rename(&dir.join(&f), &old.join(&f));
            moved.push(f);
            if let Err(why) = aside {
                moved.iter().for_each(|f| drop(h.rename(&old.join(f), &dir.join(f))));
                h.remove(&old);
                h.remove(&staged);
                return Err(format!("could not move {} aside: {why}", moved.last().unwrap()));
            }
        }
        for f in h.list(&staged) {
            self.step();
            self.rename(&staged.join(&f), &dir.join(&f));
        }
        self.helper(dir);
        h.remove(&old);
        h.remove(&staged);
        Ok(())
    }

    fn skills(&self, args: &[&str]) -> i32 {
        let h = self.host;
        let Some(at) = args.iter().position(|a| *a == "update") else { return 2 };
        let list = h
            .var("XDG_STATE_HOME")
            .map_or(self.home.join(".agents/.skill-lock.json"), |d| PathBuf::from(d).join("skills/.skill-lock.json"));
        let mut all = self.json(&list);
        let names: Vec<&str> = args[at + 1..].iter().copied().filter(|a| !a.starts_with('-')).collect();
        let tracked: Vec<String> = all["skills"].as_object().map(|s| s.keys().cloned().collect()).unwrap_or_default();
        let mut rows = Vec::new();
        h.out("Progress: resolved 1, reused 1, downloaded 0, added 1, done");
        for name in tracked.iter().filter(|n| names.is_empty() || names.contains(&n.as_str())) {
            let mut row = |status: &str, more: Option<(&str, &str)>| {
                let mut row = json!({"name": name, "scope": "global", "status": status});
                if let Some((key, text)) = more {
                    row[key] = json!(text);
                }
                rows.push(row);
            };
            if let Some(text) = self.rules.get("fail") {
                row("failed", Some(("error", text)));
                continue;
            }
            let from = self.world.join("newest/skills").join(name);
            let Some(newest) = h.read(&from.join("SKILL.md")) else {
                row("skipped", Some(("reason", "Deleted upstream")));
                continue;
            };
            if all["skills"][name]["skillFolderHash"] == json!(hash(&newest)) {
                row("up_to_date", None);
                continue;
            }
            let to = self.home.join(".agents/skills").join(name);
            self.step();
            h.remove(&to);
            self.copy_slowly(&from, &to);
            self.helper(&to);
            // Other agents get a link to that folder. Whatever else they had under the name makes way for it.
            let others = [".claude/skills", ".cursor/skills"].map(|d| self.home.join(d).join(name));
            let linked = others.iter().filter(|o| h.there(o) && h.real(o) != h.real(&to)).try_for_each(|other| {
                self.step();
                h.remove(other);
                self.step();
                h.link(&to, other)
            });
            if let Err(why) = linked {
                row("failed", Some(("error", &why)));
                continue;
            }
            all["skills"][name]["skillFolderHash"] = json!(hash(&newest));
            self.step();
            self.put(&list.with_extension("tmp"), &pretty(&all));
            self.step();
            self.rename(&list.with_extension("tmp"), &list);
            row("updated", None);
        }
        let bad = rows.iter().any(|r| r["status"] == "failed");
        h.out(&if args.contains(&"--json") { pretty(&json!(rows)) } else { format!("✓ Updated {} skill(s)", rows.len()) });
        i32::from(bad)
    }

    /// The first `bootstrap` after a `bootout` fails, as it does while launchd lets go of the old one.
    fn launchctl(&self, args: &[&str]) -> i32 {
        let h = self.host;
        let (on, busy) = (self.world.join("scheduled"), self.world.join("launchd-busy"));
        match args {
            ["bootout", ..] => {
                let was = h.there(&on);
                self.put(&busy, "");
                h.remove(&on);
                i32::from(!was)
            }
            ["bootstrap", ..] if h.there(&busy) => {
                h.remove(&busy);
                5
            }
            ["bootstrap", _, plist] => {
                self.put(&on, plist);
                0
            }
            ["print", ..] => i32::from(!h.there(&on)),
            _ => 2,
        }
    }
}
