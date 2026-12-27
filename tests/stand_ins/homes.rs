//! Homes with made-up skills in them, and a judge that says what is really on the disk.
use super::{Host, TOOLS, field, files, hash, json_of, pretty, with_marks};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn put(h: &dyn Host, file: &Path, text: &str) {
    h.make_dirs(file.parent().unwrap());
    h.write(file, text);
}

/// Makes an empty home, or one with twenty skills in it: `all`, or `usual`, where two sources cannot be reached.
/// `program` is what the names of the tools lead to.
pub fn make(h: &dyn Host, dir: &Path, scene: &str, program: &Path) {
    for d in ["home", "bin", "world/newest"] {
        h.make_dirs(&dir.join(d));
    }
    for tool in TOOLS {
        h.link(program, &dir.join("bin").join(tool)).unwrap();
    }
    if scene == "empty" {
        return;
    }
    for (kind, name, from, to) in [
        ("claude", "team/team-handbook", "3.2.0", "3.3.0"),
        ("claude", "data/sql-coach", "1.4.0", "1.5.0"),
        ("claude", "words/release-notes", "2.0.1", "2.1.0"),
        ("claude", "data/pdf-tools", "1.0.0", "1.0.0"),
        ("claude", "data/api-docs", "1.3.1", "1.3.1"),
        ("claude", "words/commit-words", "1.6.2", "1.6.2"),
        ("claude", "data/csv-doctor", "1.4.0", "1.4.0"),
        ("gemini", "map-maker", "0.8.2", "0.8.2"),
        ("gemini", "unit-names", "1.0.0", "1.0.0"),
        ("codex", "shell-safety", "1.0.0", "1.0.0"),
        ("clone", ".codex/skills/tidy-tests", "one", "two"),
        ("clone", ".claude/skills/my-notes", "one", "one"),
        ("clone", ".claude/skills/regex-tutor", "one", "one"),
        ("clone", ".codex/skills/log-reader", "one", "one"),
        ("clone", ".config/opencode/skills/recipe-cards", "one", "one"),
        ("gh", ".claude/skills/colour-check", "one", "one"),
        ("gh", ".cursor/skills/review-notes", "one", "one"),
        ("gh", ".cursor/skills/page-speed", "one", "one"),
        ("skills", "type-hints", "one", "one"),
        ("skills", "error-words", "one", "one"),
    ] {
        add(h, dir, kind, name, from, to);
    }
    put(h, &dir.join("home/.claude/skills/my-notes/guide/a.md"), "my own words\n");
    if scene == "usual" {
        put(
            h,
            &dir.join("world/unreachable"),
            "team Failed to clone marketplace repository: fatal: could not read Username for 'https://github.com': terminal prompts disabled\nmap-maker connect ETIMEDOUT 203.0.113.7:443\n",
        );
    }
}

/// Four files that all name their version, so a folder with a mix of two versions is easy to spot.
fn write_skill(h: &dyn Host, dir: &Path, name: &str, version: &str) {
    let name = name.rsplit('/').next().unwrap();
    let head = format!("---\nname: {name}\ndescription: Made up.\n---\n# {name}\n\nVersion {version}\n\nAsk for the table layout first.\n");
    put(h, &dir.join("SKILL.md"), &head);
    for f in ["guide/a.md", "guide/b.md", &format!("run-{version}.sh")] {
        put(h, &dir.join(f), &format!("Version {version}\n"));
    }
}

/// Gives a marketplace a commit that stands for everything in it.
fn stamp(h: &dyn Host, root: &Path) -> String {
    let all = files(h, root).into_iter().filter(|f| !f.ends_with(".gcs-sha"));
    let sha = hash(&all.map(|f| format!("{} {}", f.display(), h.read(&root.join(&f)).unwrap())).collect::<String>());
    put(h, &root.join(".gcs-sha"), &sha);
    sha
}

fn set(h: &dyn Host, file: &Path, change: impl FnOnce(&mut Value)) {
    let mut all = json_of(h.read(file));
    if all.is_null() {
        all = json!({});
    }
    change(&mut all);
    put(h, file, &pretty(&all));
}

fn git(h: &dyn Host, dir: &Path, args: &[&str]) {
    let (good, said) = h.git(dir, args);
    assert!(good, "git {args:?}: {said}");
}

/// Installs a skill at version `from`, with `to` waiting on its server.
pub fn add(h: &dyn Host, dir: &Path, kind: &str, name: &str, from: &str, to: &str) {
    let (home, newest) = (dir.join("home"), dir.join("world/newest").join(kind));
    let short = name.rsplit('/').next().unwrap();
    match kind {
        "claude" => {
            let (market, plugin) = name.split_once('/').unwrap();
            let plugins = home.join(".claude/plugins");
            let about = |version: &str| json!({"name": plugin, "version": version}).to_string();
            let make = |root: &Path, version: &str| {
                let own = root.join("plugins").join(plugin);
                write_skill(h, &own.join("skills").join(plugin), plugin, version);
                put(h, &own.join(".claude-plugin/plugin.json"), &about(version));
                set(h, &root.join(".claude-plugin/marketplace.json"), |m| {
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
            stamp(h, &newest.join(market));
            let commit = stamp(h, &plugins.join("marketplaces").join(market));
            let folder = plugins.join("cache").join(market).join(plugin).join(from);
            write_skill(h, &folder.join("skills").join(plugin), plugin, from);
            put(h, &folder.join(".claude-plugin/plugin.json"), &about(from));
            set(h, &plugins.join("installed_plugins.json"), |all| {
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
                write_skill(h, &root, name, version);
                put(h, &root.join(".codex-marketplace-install.json"), &json!({"revision": hash(version)}).to_string());
            }
        }
        "gemini" => {
            for (root, version) in [(newest.join(name), to), (home.join(".gemini/extensions").join(name), from)] {
                write_skill(h, &root, name, version);
                put(h, &root.join("gemini-extension.json"), &json!({"name": name, "version": version}).to_string());
            }
            set(h, &home.join(".gemini/extension_integrity.json"), |all| {
                all["store"][name] = json!(hash(from));
                all["signature"] = json!(hash(&all["store"].to_string()));
            });
        }
        "gh" | "skills" => {
            let (source, installed) = if kind == "gh" {
                (newest.join("made-up/skills").join(short), home.join(name))
            } else {
                (newest.join(name), home.join(".agents/skills").join(name))
            };
            write_skill(h, &source, short, to);
            write_skill(h, &installed, short, from);
            let text = h.read(&installed.join("SKILL.md")).unwrap();
            if kind == "gh" {
                put(h, &installed.join("SKILL.md"), &with_marks(&text, "made-up/skills", short));
            }
            set(h, &home.join(".agents/.skill-lock.json"), |all| {
                all["version"] = json!(3);
                let source = if kind == "gh" { "made-up/skills" } else { "made-up/more" };
                all["skills"][short] = json!({"source": source, "skillFolderHash": hash(&text)});
            });
        }
        "clone" => {
            let (origin, clone) = (dir.join("world/origin").join(short), home.join(name));
            write_skill(h, &origin, name, from);
            git(h, &origin, &["init", "-q", "-b", "main"]);
            git(h, &origin, &["add", "-A"]);
            git(h, &origin, &["commit", "-qm", from]);
            h.make_dirs(clone.parent().unwrap());
            git(h, dir, &["clone", "-q", origin.to_str().unwrap(), clone.to_str().unwrap()]);
            if from != to {
                h.remove(&origin.join(format!("run-{from}.sh")));
                write_skill(h, &origin, name, to);
                git(h, &origin, &["add", "-A"]);
                git(h, &origin, &["commit", "-qm", to]);
            }
        }
        other => panic!("unknown kind {other}"),
    }
}

/// The version of a skill whose four files belong together, or what is wrong with it.
fn whole(h: &dyn Host, folder: &Path) -> Result<String, String> {
    let ours = |f: &PathBuf| f.extension().is_some_and(|e| e == "md" || e == "sh") || f.ends_with("late");
    let found: Vec<(PathBuf, String)> =
        files(h, folder).into_iter().filter(ours).map(|f| (f.clone(), h.read(&folder.join(f)).unwrap_or_default())).collect();
    if found.is_empty() {
        return Err("missing".into());
    }
    let version = |text: &str| text.lines().find_map(|l| l.strip_prefix("Version ")).map(str::to_string);
    let first = found.iter().find(|(f, _)| f.ends_with("SKILL.md")).and_then(|(_, t)| version(t)).ok_or("half: no SKILL.md")?;
    let edited = found.iter().any(|(_, t)| t.contains("my own words"));
    if found.len() != 4 || (!edited && found.iter().any(|(_, t)| version(t).as_ref() != Some(&first))) {
        return Err(format!("half: {} files", found.len()));
    }
    Ok(first)
}

/// What is really on the disk, judged without any of the program's own code: the version of each skill, or what is
/// wrong with it.
pub fn check(h: &dyn Host, dir: &Path) -> Value {
    let (home, newest) = (dir.join("home"), dir.join("world/newest"));
    let mut out = json!({});
    let mut say = |name: &str, r: Result<String, String>| out[name] = json!(r.unwrap_or_else(|e| format!("BROKEN {e}")));
    let json = |file: &Path| json_of(h.read(file));
    let record = home.join(".claude/plugins/installed_plugins.json");
    match json(&record)["plugins"].as_object() {
        None if h.there(&record) => say("Claude's list", Err("cannot be read".into())),
        all => {
            for (id, row) in all.into_iter().flatten().map(|(id, rows)| (id, &rows[0])) {
                let version = whole(h, Path::new(row["installPath"].as_str().unwrap())).and_then(|v| {
                    if json!(v) == row["version"] { Ok(v) } else { Err(format!("list says {}, folder says {v}", row["version"])) }
                });
                say(id.split('@').next().unwrap(), version);
            }
        }
    }
    for name in h.list(&newest.join("codex")) {
        say(&name, whole(h, &home.join(".codex/.tmp/marketplaces").join(&name)));
    }
    let store = json(&home.join(".gemini/extension_integrity.json"));
    let signed = store["signature"] == json!(hash(&store["store"].to_string()));
    for name in h.list(&newest.join("gemini")) {
        let fits =
            |v: String| if signed && store["store"][&name] == json!(hash(&v)) { Ok(v) } else { Err("its signature does not fit".into()) };
        say(&name, whole(h, &home.join(".gemini/extensions").join(&name)).and_then(fits));
    }
    let lock = home.join(".agents/.skill-lock.json");
    let locked = json(&lock);
    if h.there(&lock) && locked.is_null() {
        say("the skills list", Err("cannot be read".into()));
    }
    for skills in [".claude", ".codex", ".cursor", ".config/opencode", ".agents"].map(|d| home.join(d).join("skills")) {
        for name in h.list(&skills) {
            let place = skills.join(&name);
            if name.starts_with('.') {
                say(&name, Err("left behind".into()));
                continue;
            }
            let mut state = whole(h, &place);
            if h.there(&place.join(".git")) {
                let (good, changes) = h.git(&place, &["status", "--porcelain"]);
                if !good || changes.lines().any(|l| l != " M guide/a.md") {
                    state = Err(format!("git: {changes}"));
                }
            }
            say(&name, state);
        }
    }
    for (name, by_skills) in h
        .list(&newest.join("skills"))
        .into_iter()
        .map(|n| (n, true))
        .chain(h.list(&newest.join("gh/made-up/skills")).into_iter().map(|n| (n, false)))
    {
        let row = &locked["skills"][&name];
        let own = home.join(".agents/skills").join(&name);
        if row.is_null() {
            say(&name, Err("no longer in the skills list".into()));
        } else if by_skills && !h.is_dir(&own) {
            say(&name, Err("missing".into()));
        } else if by_skills
            && let Some(text) = h.read(&own.join("SKILL.md"))
            && row["skillFolderHash"] != json!(hash(&text))
        {
            say(&name, Err("the list names another version".into()));
        } else if !by_skills
            && let Some(text) = [".claude", ".cursor", ".codex", ".agents"]
                .iter()
                .find_map(|d| h.read(&home.join(d).join("skills").join(&name).join("SKILL.md")))
            && field(&text, "github-tree-sha").is_some_and(|sha| row["skillFolderHash"] != json!(sha))
        {
            say(&name, Err("the list names another version".into()));
        }
    }
    out
}
