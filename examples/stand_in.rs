//! Plays claude, codex, gemini, gh, pnpm, npx, launchctl and git, by the name it is started under.
//!
//! Each one writes to the disk in the same order as the real tool, so stopping it halfway leaves what the real one
//! would leave. `STAND_IN` names a folder with `newest` (what the servers have), `rules` (what goes wrong) and
//! `calls` (what was asked). A line `NAME TEXT` in `unreachable` makes one source fail. Nothing here uses the network.
//!
//! A rule is `WORDS => ACTION; ACTION`, where WORDS is part of the command line. The actions are `slow MS`, `hang`,
//! `hang-at N`, `die-at N`, `parent-at N`, `both-at N`, `fail TEXT`, `exit N`, `lie`, `stubborn`, `child`,
//! `each MS`, which makes every step slow, `plan-then TEXT` and `errors TEXT`, which are what gh and codex say when
//! they end too early, and `count`, which notes every step in the file `steps`.
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::fs;
use std::os::unix::fs::symlink;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, exit};
use std::time::Duration;

const TOOLS: [&str; 8] = ["claude", "codex", "gemini", "gh", "pnpm", "npx", "git", "launchctl"];

thread_local! {
    static STEP: Cell<u32> = const { Cell::new(0) };
    static ACTIONS: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let name = Path::new(&args[0]).file_name().unwrap().to_string_lossy().into_owned();
    let rest: Vec<&str> = args[1..].iter().map(String::as_str).collect();
    if !TOOLS.contains(&name.as_str()) {
        return control(&rest);
    }
    let world = PathBuf::from(std::env::var_os("STAND_IN").expect("STAND_IN"));
    let home = PathBuf::from(std::env::var_os("HOME").expect("HOME"));
    let line = format!("{name} {}", rest.join(" "));
    append(&world.join("calls"), &line);
    let rules = fs::read_to_string(world.join("rules")).unwrap_or_default();
    if let Some(actions) = rules.lines().filter_map(|l| l.split_once(" => ")).find(|(words, _)| line.contains(words)) {
        let split = actions.1.split(';').map(str::trim).map(|a| a.split_once(' ').unwrap_or((a, "")));
        ACTIONS.set(split.map(|(a, b)| (a.into(), b.into())).collect());
    }
    if has("stubborn").is_some() {
        unsafe { libc::signal(libc::SIGTERM, libc::SIG_IGN) };
    }
    if let Some(ms) = has("slow") {
        std::thread::sleep(Duration::from_millis(ms.parse().unwrap()));
    }
    if has("hang").is_some() {
        hang();
    }
    let code = match name.as_str() {
        "claude" => claude(&world, &home, &rest),
        "codex" => codex(&world, &home, &rest),
        "gemini" => gemini(&world, &home, &rest),
        "gh" => gh(&world, &home, &rest),
        "pnpm" | "npx" => skills(&world, &home, &rest),
        "launchctl" => launchctl(&world, &rest),
        _ => git(&rest),
    };
    exit(has("exit").map_or(code, |n| n.parse().unwrap()));
}

fn has(action: &str) -> Option<String> {
    ACTIONS.with_borrow(|all| all.iter().find(|(a, _)| a == action).map(|(_, b)| b.clone()))
}

fn hang() -> ! {
    loop {
        std::thread::sleep(Duration::from_secs(60));
    }
}

/// Called before every change to the disk, so a rule can stop the tool at each of them.
fn step() {
    let n = STEP.get() + 1;
    STEP.set(n);
    let at = |action: &str| has(action).is_some_and(|v| v.parse() == Ok(n));
    if has("count").is_some() {
        append(&PathBuf::from(std::env::var_os("STAND_IN").unwrap()).join("steps"), "step");
    }
    unsafe {
        if at("parent-at") || at("both-at") {
            libc::kill(libc::getppid(), libc::SIGKILL);
        }
        if at("die-at") || at("both-at") {
            libc::kill(libc::getpid(), libc::SIGKILL);
        }
    }
    if at("hang-at") {
        hang();
    }
    if let Some(ms) = has("each") {
        std::thread::sleep(Duration::from_millis(ms.parse().unwrap()));
    }
}

fn append(file: &Path, line: &str) {
    use std::io::Write;
    let mut f = fs::OpenOptions::new().create(true).append(true).open(file).unwrap();
    f.write_all(format!("{line}\n").as_bytes()).unwrap();
}

fn put(file: &Path, text: impl AsRef<[u8]>) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

/// Why this source cannot be reached, if it cannot.
fn unreachable(world: &Path, name: &str) -> Option<String> {
    let all = fs::read_to_string(world.join("unreachable")).unwrap_or_default();
    all.lines().filter_map(|l| l.split_once(' ')).find(|(n, _)| *n == name).map(|(_, why)| why.to_string())
}

fn read_json(file: &Path) -> Value {
    fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null)
}

fn files(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut queue = vec![dir.to_path_buf()];
    while let Some(d) = queue.pop() {
        for e in fs::read_dir(d).into_iter().flatten().flatten() {
            if e.file_name() == ".git" {
                continue;
            }
            if e.file_type().unwrap().is_dir() { queue.push(e.path()) } else { found.push(e.path()) }
        }
    }
    found.sort();
    found
}

/// Copies file by file, each of them a step.
fn copy_slowly(from: &Path, to: &Path) {
    for f in files(from) {
        step();
        put(&to.join(f.strip_prefix(from).unwrap()), fs::read(&f).unwrap());
    }
}

fn hash(text: &str) -> String {
    let h = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    format!("{h:016x}{h:016x}{h:016x}")[..40].to_string()
}

/// A second process that keeps writing into the folder, as a tool's own helper might.
#[expect(clippy::zombie_processes, reason = "it has to outlive this program")]
fn helper(dir: &Path) {
    if has("child").is_some() {
        let script = format!("while :; do echo x >> '{}/late'; sleep 0.02; done", dir.display());
        Command::new("/bin/sh").args(["-c", &script]).spawn().unwrap();
    }
}

fn claude(world: &Path, home: &Path, args: &[&str]) -> i32 {
    let plugins = home.join(".claude/plugins");
    let record = plugins.join("installed_plugins.json");
    let failed = |command: &str, text: &str| {
        println!("{}", json!({"command": command, "outcome": "failed", "message": text, "failureCode": "error_unknown"}));
        eprintln!("✘ Failed: {text}");
        1
    };
    match args {
        ["plugin", "list", "--json"] => {
            if let Some(text) = has("fail") {
                eprintln!("✘ {text}");
                return 1;
            }
            let mut list = vec![json!({"id": "part-of-claude@builtin", "version": "unknown", "scope": "user"})];
            for (id, entries) in read_json(&record)["plugins"].as_object().into_iter().flatten() {
                for e in entries.as_array().unwrap() {
                    let mut e = e.clone();
                    e["id"] = json!(id);
                    list.push(e);
                }
            }
            eprintln!("a warning that has nothing to do with the list");
            println!("{}", serde_json::to_string_pretty(&list).unwrap());
            0
        }
        ["plugin", "marketplace", "update", rest @ ..] => {
            let markets = plugins.join("marketplaces");
            let all: Vec<String> = match rest.first() {
                Some(name) => vec![name.to_string()],
                None => fs::read_dir(&markets).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect(),
            };
            let mut good = 0;
            for name in &all {
                if let Some(text) = has("fail").or_else(|| unreachable(world, name)) {
                    if rest.is_empty() {
                        continue;
                    }
                    return failed("marketplace-update", &format!("Failed to refresh marketplace '{name}': {text}"));
                }
                good += 1;
                if has("lie").is_some() {
                    continue;
                }
                let clone = markets.join(format!("{name}..~abcdef"));
                copy_slowly(&world.join("newest/claude").join(name), &clone);
                step();
                let _ = fs::remove_dir_all(markets.join(name));
                step();
                fs::rename(clone, markets.join(name)).unwrap();
            }
            if rest.contains(&"--json") {
                println!("{}", json!({"command": "marketplace-update", "outcome": "ok", "marketplace": all[0]}));
            } else {
                println!("Updating marketplaces...");
                if good < all.len() {
                    println!("✘ Updated {good} marketplaces, but not all");
                    return 1;
                }
                println!("✔ Successfully updated {good} marketplaces");
            }
            0
        }
        ["plugin", "update", id, ..] => {
            if let Some(text) = has("fail") {
                return failed("update", &text);
            }
            let (name, market) = id.split_once('@').unwrap();
            let mut all = read_json(&record);
            let source = plugins.join("marketplaces").join(market).join("plugins").join(name);
            let newest = read_json(&source.join(".claude-plugin/plugin.json"));
            let Some(newest) = newest["version"].as_str() else {
                return failed("update", &format!("Plugin \"{name}\" not found"));
            };
            let old = all["plugins"][*id][0]["version"].as_str().unwrap().to_string();
            let done = |outcome: &str| {
                println!(
                    "{}",
                    json!({"command": "update", "outcome": "ok", "plugin": id, "message": "…",
                    "updateOutcome": outcome, "oldVersion": old, "newVersion": newest})
                );
                0
            };
            if old == newest {
                return done("up_to_date");
            }
            if has("lie").is_some() {
                return done("updated");
            }
            let folder = plugins.join("cache").join(market).join(name).join(newest);
            // The real one takes a folder that is already there as it is, even when half of it is missing.
            if !folder.exists() {
                copy_slowly(&source, &folder);
            }
            helper(&folder);
            all["plugins"][*id][0]["version"] = json!(newest);
            let commit = fs::read_to_string(plugins.join("marketplaces").join(market).join(".gcs-sha")).unwrap();
            all["plugins"][*id][0]["gitCommitSha"] = json!(commit);
            all["plugins"][*id][0]["installPath"] = json!(folder);
            step();
            put(&record.with_extension("tmp"), serde_json::to_string_pretty(&all).unwrap());
            step();
            fs::rename(record.with_extension("tmp"), &record).unwrap();
            eprintln!("a warning that has nothing to do with the result");
            done("updated")
        }
        _ => 2,
    }
}

fn codex(world: &Path, home: &Path, args: &[&str]) -> i32 {
    let markets = home.join(".codex/.tmp/marketplaces");
    let mut names: Vec<String> = fs::read_dir(&markets)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().into_string().unwrap())
        .filter(|n| !n.starts_with('.'))
        .collect();
    names.sort();
    match args {
        ["plugin", "marketplace", "list", "--json"] => {
            if let Some(text) = has("fail") {
                eprintln!("Error: {text}");
                return 1;
            }
            let row = |n: &String| json!({"name": n, "root": markets.join(n), "marketplaceSource": {"sourceType": "git", "source": "https://example.test/x.git"}});
            println!("{}", json!({"marketplaces": names.iter().map(row).collect::<Vec<_>>()}));
            0
        }
        ["plugin", "marketplace", "upgrade", rest @ ..] => {
            let wanted: Vec<&String> = names.iter().filter(|n| rest.first().is_none_or(|r| r.starts_with('-') || r == n)).collect();
            if let Some(text) = has("fail") {
                eprintln!("Failed to upgrade marketplace `{}`: {text}\nError: 1 upgrade failure(s) occurred.", wanted[0]);
                return 1;
            }
            if let Some(text) = has("errors") {
                println!(
                    "{}",
                    json!({"selectedMarketplaces": wanted, "upgradedRoots": [], "errors": [{"marketplaceName": wanted[0], "message": text}]})
                );
                return 0;
            }
            for name in &wanted {
                let (from, to) = (world.join("newest/codex").join(name), markets.join(name));
                let staged = markets.join(".staging/new");
                let _ = fs::remove_dir_all(markets.join(".staging"));
                copy_slowly(&from, &staged);
                step();
                fs::rename(&to, markets.join(".staging/old")).unwrap();
                step();
                fs::rename(&staged, &to).unwrap();
                step();
                fs::remove_dir_all(markets.join(".staging")).unwrap();
            }
            if rest.contains(&"--json") {
                println!("{}", json!({"selectedMarketplaces": wanted, "upgradedRoots": [], "errors": []}));
            } else {
                println!("{}", if wanted.is_empty() { "No configured Git marketplaces to upgrade." } else { "Upgraded." });
            }
            0
        }
        _ => 2,
    }
}

/// Clears the old folder before it writes the new one, and signs one file that lists every extension.
fn gemini(world: &Path, home: &Path, args: &[&str]) -> i32 {
    let (dir, store) = (home.join(".gemini/extensions"), home.join(".gemini/extension_integrity.json"));
    let ["extensions", "update", which] = args else { return 2 };
    let names: Vec<String> = if *which == "--all" {
        fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect()
    } else {
        vec![which.to_string()]
    };
    for name in names {
        let (from, to) = (world.join("newest/gemini").join(&name), dir.join(&name));
        let version = |d: &Path| read_json(&d.join("gemini-extension.json"))["version"].as_str().unwrap_or("?").to_string();
        if let Some(text) = has("fail").or_else(|| unreachable(world, &name)) {
            // The real one says so and still ends as if all went well.
            eprintln!("Failed to check for updates for extension \"{name}\": {text}");
            println!("Extension \"{name}\" is already up to date.");
            continue;
        }
        let (old, new) = (version(&to), version(&from));
        if old == new {
            println!("Extension \"{name}\" is already up to date.");
            continue;
        }
        step();
        let _ = fs::remove_dir_all(&to);
        copy_slowly(&from, &to);
        helper(&to);
        let mut all = read_json(&store);
        all["store"][&name] = json!(hash(&new));
        all["signature"] = json!(hash(&all["store"].to_string()));
        step();
        put(&store, "");
        step();
        put(&store, all.to_string());
        println!("Extension \"{name}\" successfully updated: {old} → {new}.");
    }
    0
}

fn field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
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

fn gh(world: &Path, home: &Path, args: &[&str]) -> i32 {
    let ["skill", "update", "--all", rest @ ..] = args else { return 2 };
    if let Some(text) = has("fail") {
        eprintln!("{text}");
        return 1;
    }
    let roots: Vec<PathBuf> = match rest {
        ["--dir", dir] => vec![PathBuf::from(dir)],
        _ => [".agents/skills", ".claude/skills", ".codex/skills", ".cursor/skills"].map(|d| home.join(d)).into(),
    };
    let (mut code, mut said) = (0, false);
    let mut news = Vec::new();
    let below = |d: &Path| -> Vec<PathBuf> {
        fs::read_dir(d).into_iter().flatten().flatten().filter(|e| e.file_type().unwrap().is_dir()).map(|e| e.path()).collect()
    };
    // It finds NAME/SKILL.md and one folder deeper, and names the deeper ones ABOVE/NAME.
    let found = roots
        .iter()
        .flat_map(|r| {
            below(r).into_iter().flat_map(|d| {
                if d.join("SKILL.md").exists() { vec![(r.clone(), d)] } else { below(&d).into_iter().map(|e| (r.clone(), e)).collect() }
            })
        })
        .collect::<Vec<_>>();
    for (root, dir) in found {
        let Ok(text) = fs::read_to_string(dir.join("SKILL.md")) else { continue };
        let name = dir.strip_prefix(&root).unwrap().display().to_string();
        let Some(repo) = field(&text, "github-repo") else {
            eprintln!(
                "! {name} has no GitHub metadata. Run `gh skill update {name}` interactively to add metadata, or reinstall to enable updates"
            );
            continue;
        };
        let repo = repo.trim_start_matches("https://github.com/").to_string();
        if !repo.contains('/') {
            eprintln!("! Skipping {name}: invalid repository metadata: {repo}");
            continue;
        }
        if let Some(text) = unreachable(world, &repo) {
            // The real one names one skill of a repository it cannot reach, and stays silent about the others.
            if !std::mem::replace(&mut said, true) {
                eprintln!("! Skipping {name}: could not resolve {repo}: {text}");
            }
            continue;
        }
        let from = world.join("newest/gh").join(&repo).join(field(&text, "github-path").unwrap());
        let newest = fs::read_to_string(from.join("SKILL.md")).unwrap();
        if hash(&newest) != field(&text, "github-tree-sha").unwrap() {
            news.push((name, repo, from, dir, newest));
        }
    }
    if news.is_empty() {
        eprintln!("All skills are up to date.");
        return code;
    }
    let lock = home.join(".agents/.skill-lock.json");
    eprintln!("\n{} update(s) available:", news.len());
    if let Some(text) = has("plan-then") {
        eprintln!("{text}");
        return 1;
    }
    for (name, repo, _, dir, newest) in &news {
        let old = fs::read_to_string(dir.join("SKILL.md")).unwrap();
        println!("  • {name} ({repo}) {} > {} [main]", &field(&old, "github-tree-sha").unwrap()[..7], &hash(newest)[..7]);
    }
    eprintln!();
    for (name, repo, from, dir, newest) in news {
        let short = name.rsplit('/').next().unwrap();
        if world.join("breaks").join(short).exists() {
            eprintln!("X Failed to update {name}: could not write");
            code = 1;
            continue;
        }
        let path = from.file_name().unwrap().to_str().unwrap();
        let staged = dir.with_file_name(format!(".{short}.gh-skill-update-1"));
        copy_slowly(&from, &staged);
        step();
        put(&staged.join("SKILL.md"), with_marks(&newest, &repo, path));
        // It writes its list of skills in place: emptied first, then filled.
        let mut all = read_json(&lock);
        if all.is_null() {
            all = json!({"version": 3, "skills": {}});
        }
        all["skills"][short] = json!({"source": repo, "skillFolderHash": hash(&newest)});
        step();
        put(&lock, "");
        step();
        put(&lock, serde_json::to_string_pretty(&all).unwrap());
        // The folder stays, and what is in it moves out and in one by one.
        let old = dir.with_file_name(format!(".{short}.gh-skill-backup-1"));
        fs::create_dir_all(&old).unwrap();
        let mut moved = Vec::new();
        let stuck = fs::read_dir(&dir).unwrap().flatten().find_map(|e| {
            step();
            moved.push(e.file_name());
            fs::rename(e.path(), old.join(e.file_name()))
                .err()
                .map(|why| format!("could not move {} aside: {why}", e.file_name().display()))
        });
        if let Some(why) = stuck {
            moved.iter().for_each(|f| drop(fs::rename(old.join(f), dir.join(f))));
            let _ = (fs::remove_dir_all(&old), fs::remove_dir_all(&staged));
            eprintln!("X Failed to update {name}: {why}");
            code = 1;
            continue;
        }
        for e in fs::read_dir(&staged).unwrap().flatten() {
            step();
            fs::rename(e.path(), dir.join(e.file_name())).unwrap();
        }
        helper(&dir);
        fs::remove_dir_all(old).unwrap();
        fs::remove_dir_all(staged).unwrap();
        println!("Updated {name}");
    }
    code
}

fn skills(world: &Path, home: &Path, args: &[&str]) -> i32 {
    let Some(at) = args.iter().position(|a| *a == "update") else { return 2 };
    let lock = std::env::var_os("XDG_STATE_HOME")
        .map_or(home.join(".agents/.skill-lock.json"), |d| PathBuf::from(d).join("skills/.skill-lock.json"));
    let mut all = read_json(&lock);
    let names: Vec<&str> = args[at + 1..].iter().copied().filter(|a| !a.starts_with('-')).collect();
    let tracked: Vec<String> = all["skills"].as_object().map(|s| s.keys().cloned().collect()).unwrap_or_default();
    let mut rows = Vec::new();
    println!("Progress: resolved 1, reused 1, downloaded 0, added 1, done");
    for name in tracked.iter().filter(|n| names.is_empty() || names.contains(&n.as_str())) {
        if let Some(text) = has("fail") {
            rows.push(json!({"name": name, "scope": "global", "status": "failed", "error": text}));
            continue;
        }
        let from = world.join("newest/skills").join(name);
        let Ok(newest) = fs::read_to_string(from.join("SKILL.md")) else {
            rows.push(json!({"name": name, "scope": "global", "status": "skipped", "reason": "Deleted upstream"}));
            continue;
        };
        if all["skills"][name]["skillFolderHash"] == json!(hash(&newest)) {
            rows.push(json!({"name": name, "scope": "global", "status": "up_to_date"}));
            continue;
        }
        let to = home.join(".agents/skills").join(name);
        step();
        let _ = fs::remove_dir_all(&to);
        copy_slowly(&from, &to);
        helper(&to);
        // Other agents get a link to that folder. Whatever else they had under the name makes way for it.
        for other in [".claude/skills", ".cursor/skills"].map(|d| home.join(d).join(name)) {
            if fs::symlink_metadata(&other).is_ok() && fs::canonicalize(&other).ok() != fs::canonicalize(&to).ok() {
                step();
                let _ = fs::remove_file(&other).or_else(|_| fs::remove_dir_all(&other));
                step();
                symlink(&to, &other).unwrap();
            }
        }
        all["skills"][name]["skillFolderHash"] = json!(hash(&newest));
        step();
        put(&lock.with_extension("tmp"), serde_json::to_string_pretty(&all).unwrap());
        step();
        fs::rename(lock.with_extension("tmp"), &lock).unwrap();
        rows.push(json!({"name": name, "scope": "global", "status": "updated"}));
    }
    let bad = rows.iter().any(|r| r["status"] == "failed");
    if args.contains(&"--json") {
        println!("{}", serde_json::to_string_pretty(&rows).unwrap());
    } else {
        println!("✓ Updated {} skill(s)", rows.len());
    }
    i32::from(bad)
}

/// The first `bootstrap` after a `bootout` fails, as it does while launchd lets go of the old one.
fn launchctl(world: &Path, args: &[&str]) -> i32 {
    let (on, busy) = (world.join("scheduled"), world.join("launchd-busy"));
    match args {
        ["bootout", ..] => {
            put(&busy, "");
            i32::from(fs::remove_file(on).is_err())
        }
        ["bootstrap", ..] if fs::remove_file(&busy).is_ok() => 5,
        ["bootstrap", _, plist] => {
            put(&on, plist);
            0
        }
        ["print", ..] => i32::from(!on.exists()),
        _ => 2,
    }
}

/// The real git, unless a rule says otherwise.
fn git(args: &[&str]) -> i32 {
    if let Some(text) = has("fail") {
        eprintln!("{text}");
        return 128;
    }
    panic!("{}", Command::new("/usr/bin/git").args(args).exec());
}

// Making a home to try things in.

fn control(args: &[&str]) {
    let at = |i: usize| args.get(i).copied().unwrap_or_else(|| panic!("see the comment at the top of examples/stand_in.rs"));
    let dir = Path::new(at(1));
    match at(0) {
        "make" => make(dir, args.get(2).copied().unwrap_or("empty")),
        "add" => add(dir, at(2), at(3), at(4), at(5)),
        "rule" => append(&dir.join("world/rules"), at(2)),
        "check" => println!("{}", serde_json::to_string_pretty(&check(dir)).unwrap()),
        other => panic!("unknown: {other}"),
    }
}

fn make(dir: &Path, scene: &str) {
    let (home, bin) = (dir.join("home"), dir.join("bin"));
    for d in [&home, &bin, &dir.join("world/newest")] {
        fs::create_dir_all(d).unwrap();
    }
    let me = std::env::current_exe().unwrap();
    for tool in TOOLS {
        symlink(&me, bin.join(tool)).unwrap();
    }
    if scene == "empty" {
        return;
    }
    for (name, from, to) in [
        ("team/team-handbook", "3.2.0", "3.3.0"),
        ("data/sql-coach", "1.4.0", "1.5.0"),
        ("words/release-notes", "2.0.1", "2.1.0"),
        ("data/pdf-tools", "1.0.0", "1.0.0"),
        ("data/api-docs", "1.3.1", "1.3.1"),
        ("words/commit-words", "1.6.2", "1.6.2"),
        ("data/csv-doctor", "1.4.0", "1.4.0"),
    ] {
        add(dir, "claude", name, from, to);
    }
    add(dir, "gemini", "map-maker", "0.8.2", "0.8.2");
    add(dir, "gemini", "unit-names", "1.0.0", "1.0.0");
    add(dir, "codex", "shell-safety", "1.0.0", "1.0.0");
    add(dir, "clone", ".codex/skills/tidy-tests", "one", "two");
    for name in
        [".claude/skills/my-notes", ".claude/skills/regex-tutor", ".codex/skills/log-reader", ".config/opencode/skills/recipe-cards"]
    {
        add(dir, "clone", name, "one", "one");
    }
    put(&home.join(".claude/skills/my-notes/guide/a.md"), "my own words\n");
    for name in [".claude/skills/colour-check", ".cursor/skills/review-notes", ".cursor/skills/page-speed"] {
        add(dir, "gh", name, "one", "one");
    }
    for name in ["type-hints", "error-words"] {
        add(dir, "skills", name, "one", "one");
    }
    if scene == "usual" {
        append(
            &dir.join("world/unreachable"),
            "team Failed to clone marketplace repository: fatal: could not read Username for 'https://github.com': terminal prompts disabled",
        );
        append(&dir.join("world/unreachable"), "map-maker connect ETIMEDOUT 203.0.113.7:443");
    }
}

/// Four files that all name their version, so a folder with a mix of two versions is easy to spot.
fn write_skill(dir: &Path, name: &str, version: &str) {
    let name = name.rsplit('/').next().unwrap();
    put(
        &dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: Made up.\n---\n# {name}\n\nVersion {version}\n\nAsk for the table layout first.\n"),
    );
    for f in ["guide/a.md", "guide/b.md", &format!("run-{version}.sh")] {
        put(&dir.join(f), format!("Version {version}\n"));
    }
}

/// Gives a marketplace a commit that stands for everything in it.
fn stamp(root: &Path) -> String {
    let all: String = files(root)
        .iter()
        .filter(|f| !f.ends_with(".gcs-sha"))
        .map(|f| format!("{} {}", f.display(), fs::read_to_string(f).unwrap()))
        .collect();
    let sha = hash(&all.replace(&root.display().to_string(), ""));
    put(&root.join(".gcs-sha"), &sha);
    sha
}

fn set(file: &Path, change: impl FnOnce(&mut Value)) {
    let mut all = read_json(file);
    if all.is_null() {
        all = json!({});
    }
    change(&mut all);
    put(file, serde_json::to_string_pretty(&all).unwrap());
}

fn run_git(dir: &Path, args: &[&str]) {
    let env = [
        ("GIT_CONFIG_GLOBAL", "/dev/null"),
        ("GIT_AUTHOR_NAME", "t"),
        ("GIT_AUTHOR_EMAIL", "t@example.com"),
        ("GIT_COMMITTER_NAME", "t"),
        ("GIT_COMMITTER_EMAIL", "t@example.com"),
    ];
    let done = Command::new("/usr/bin/git").arg("-C").arg(dir).args(args).envs(env).output().unwrap();
    assert!(done.status.success(), "{args:?} {}", String::from_utf8_lossy(&done.stderr));
}

/// Installs a skill at version `from`, with `to` waiting on its server.
fn add(dir: &Path, kind: &str, name: &str, from: &str, to: &str) {
    let (home, newest) = (dir.join("home"), dir.join("world/newest").join(kind));
    match kind {
        "claude" => {
            let (market, plugin) = name.split_once('/').unwrap();
            let plugins = home.join(".claude/plugins");
            let make = |root: &Path, version: &str| {
                write_skill(&root.join("plugins").join(plugin).join("skills").join(plugin), plugin, version);
                put(
                    &root.join("plugins").join(plugin).join(".claude-plugin/plugin.json"),
                    json!({"name": plugin, "version": version}).to_string(),
                );
                set(&root.join(".claude-plugin/marketplace.json"), |m| {
                    m["name"] = json!(market);
                    let row = json!({"name": plugin, "source": format!("./plugins/{plugin}")});
                    match m["plugins"].as_array_mut() {
                        Some(all) => all.push(row),
                        None => m["plugins"] = json!([row]),
                    }
                });
            };
            make(&newest.join(market), to);
            make(&plugins.join("marketplaces").join(market), from);
            stamp(&newest.join(market));
            let commit = stamp(&plugins.join("marketplaces").join(market));
            let folder = plugins.join("cache").join(market).join(plugin).join(from);
            write_skill(&folder.join("skills").join(plugin), plugin, from);
            put(&folder.join(".claude-plugin/plugin.json"), json!({"name": plugin, "version": from}).to_string());
            set(&plugins.join("installed_plugins.json"), |all| {
                all["version"] = json!(2);
                all["plugins"][format!("{plugin}@{market}")] = json!([{"scope": "user", "installPath": folder, "version": from}]);
                // Every plugin of this marketplace came from the state it is in now.
                for (_, row) in all["plugins"].as_object_mut().unwrap().iter_mut().filter(|(id, _)| id.ends_with(&format!("@{market}"))) {
                    row[0]["gitCommitSha"] = json!(commit);
                }
            });
        }
        "codex" => {
            for (root, version) in [(newest.join(name), to), (home.join(".codex/.tmp/marketplaces").join(name), from)] {
                write_skill(&root, name, version);
                put(&root.join(".codex-marketplace-install.json"), json!({"revision": hash(version)}).to_string());
            }
        }
        "gemini" => {
            for (root, version) in [(newest.join(name), to), (home.join(".gemini/extensions").join(name), from)] {
                write_skill(&root, name, version);
                put(&root.join("gemini-extension.json"), json!({"name": name, "version": version}).to_string());
            }
            set(&home.join(".gemini/extension_integrity.json"), |all| {
                all["store"][name] = json!(hash(from));
                all["signature"] = json!(hash(&all["store"].to_string()));
            });
        }
        "gh" => {
            let (short, installed) = (name.rsplit('/').next().unwrap(), home.join(name));
            write_skill(&newest.join("made-up/skills").join(short), short, to);
            write_skill(&installed, short, from);
            let text = fs::read_to_string(installed.join("SKILL.md")).unwrap();
            put(&installed.join("SKILL.md"), with_marks(&text, "made-up/skills", short));
            set(&home.join(".agents/.skill-lock.json"), |all| {
                all["version"] = json!(3);
                all["skills"][short] = json!({"source": "made-up/skills", "skillFolderHash": hash(&text)});
            });
        }
        "skills" => {
            write_skill(&newest.join(name), name, to);
            let installed = home.join(".agents/skills").join(name);
            write_skill(&installed, name, from);
            let text = fs::read_to_string(installed.join("SKILL.md")).unwrap();
            set(&home.join(".agents/.skill-lock.json"), |all| {
                all["version"] = json!(3);
                all["skills"][name] = json!({"source": "made-up/more", "skillFolderHash": hash(&text)});
            });
        }
        "clone" => {
            let origin = dir.join("world/origin").join(name.rsplit('/').next().unwrap());
            write_skill(&origin, name, from);
            run_git(&origin, &["init", "-q", "-b", "main"]);
            run_git(&origin, &["add", "-A"]);
            run_git(&origin, &["commit", "-qm", from]);
            let to_dir = home.join(name);
            fs::create_dir_all(to_dir.parent().unwrap()).unwrap();
            run_git(dir, &["clone", "-q", origin.to_str().unwrap(), to_dir.to_str().unwrap()]);
            if from != to {
                fs::remove_file(origin.join(format!("run-{from}.sh"))).unwrap();
                write_skill(&origin, name, to);
                run_git(&origin, &["add", "-A"]);
                run_git(&origin, &["commit", "-qm", to]);
            }
        }
        other => panic!("unknown kind {other}"),
    }
}

/// What is really on the disk, judged without any of the program's own code: the version of each skill, or what is
/// wrong with it.
fn check(dir: &Path) -> Value {
    let home = dir.join("home");
    let mut out = json!({});
    let whole = |folder: &Path| -> Result<String, String> {
        let found: Vec<_> = files(folder)
            .into_iter()
            .filter(|f| {
                let n = f.file_name().unwrap().to_string_lossy();
                n == "SKILL.md" || n.ends_with(".md") || n.ends_with(".sh") || n == "late"
            })
            .collect();
        if found.is_empty() {
            return Err("missing".into());
        }
        let version =
            |f: &PathBuf| fs::read_to_string(f).unwrap_or_default().lines().find_map(|l| l.strip_prefix("Version ")).map(str::to_string);
        let first = found.iter().find(|f| f.ends_with("SKILL.md")).and_then(version).ok_or("half: no SKILL.md")?;
        let edited = found.iter().any(|f| fs::read_to_string(f).is_ok_and(|t| t.contains("my own words")));
        if found.len() != 4 || (!edited && found.iter().any(|f| version(f).as_ref() != Some(&first))) {
            return Err(format!("half: {} files", found.len()));
        }
        Ok(first)
    };
    let mut say = |name: &str, r: Result<String, String>| out[name] = json!(r.unwrap_or_else(|e| format!("BROKEN {e}")));
    let list = |d: &Path| -> Vec<(String, PathBuf)> {
        let mut all: Vec<_> =
            fs::read_dir(d).into_iter().flatten().flatten().map(|e| (e.file_name().into_string().unwrap(), e.path())).collect();
        all.sort();
        all
    };
    let record = home.join(".claude/plugins/installed_plugins.json");
    if record.exists() {
        match read_json(&record)["plugins"].as_object() {
            None => say("Claude's list", Err("cannot be read".into())),
            Some(all) => {
                for (id, e) in all {
                    let name = id.split('@').next().unwrap();
                    let folder = PathBuf::from(e[0]["installPath"].as_str().unwrap());
                    say(
                        name,
                        whole(&folder).and_then(|v| {
                            if json!(v) == e[0]["version"] { Ok(v) } else { Err(format!("list says {}, folder says {v}", e[0]["version"])) }
                        }),
                    );
                }
            }
        }
    }
    for n in fs::read_dir(dir.join("world/newest/codex")).into_iter().flatten().flatten() {
        let name = n.file_name().into_string().unwrap();
        say(&name, whole(&home.join(".codex/.tmp/marketplaces").join(&name)));
    }
    let store = read_json(&home.join(".gemini/extension_integrity.json"));
    for n in fs::read_dir(dir.join("world/newest/gemini")).into_iter().flatten().flatten() {
        let name = n.file_name().into_string().unwrap();
        let signed = store["signature"] == json!(hash(&store["store"].to_string()));
        say(
            &name,
            whole(&home.join(".gemini/extensions").join(&name)).and_then(|v| {
                if signed && store["store"][&name] == json!(hash(&v)) { Ok(v) } else { Err("its signature does not fit".into()) }
            }),
        );
    }
    let lock = home.join(".agents/.skill-lock.json");
    let locked = read_json(&lock);
    if lock.exists() && locked.is_null() {
        say("the skills list", Err("cannot be read".into()));
    }
    for skills in [".claude", ".codex", ".cursor", ".config/opencode", ".agents"].map(|d| home.join(d).join("skills")) {
        for (name, path) in list(&skills) {
            if name.starts_with('.') {
                say(&name, Err("left behind".into()));
                continue;
            }
            let mut state = whole(&path);
            if path.join(".git").exists() {
                let git = Command::new("/usr/bin/git").arg("-C").arg(&path).args(["status", "--porcelain"]).output().unwrap();
                let changes = String::from_utf8_lossy(&git.stdout).into_owned();
                if !git.status.success() || changes.lines().any(|l| l != " M guide/a.md") {
                    state = Err(format!("git: {changes}{}", String::from_utf8_lossy(&git.stderr)));
                }
            }
            say(&name, state);
        }
    }
    for kind in ["skills", "gh/made-up/skills"] {
        for (name, path) in list(&dir.join("world/newest").join(kind)) {
            if locked["skills"][&name].is_null() {
                say(&name, Err("no longer in the skills list".into()));
            } else if kind == "skills"
                && let Ok(text) = fs::read_to_string(home.join(".agents/skills").join(&name).join("SKILL.md"))
                && locked["skills"][&name]["skillFolderHash"] != json!(hash(&text))
            {
                say(&name, Err("the list names another version".into()));
            } else if kind == "skills" && !home.join(".agents/skills").join(&name).exists() {
                say(&name, Err("missing".into()));
            }
            let _ = path;
        }
    }
    out
}
